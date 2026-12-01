//! Synthetic local-wave LDS allocation tests derived from VIctory-NVIDIA #822
//! (henriazz10, 177ac8aeef45277cf79225183ee9e40d5581ef45) and #388
//! (fromrivertothesea, 05d7e0a310970aa287a7bb5817f82e50db34f21e).
//! Fixtures are synthetic; no title instructions or containers are embedded.

use super::*;

#[derive(Clone, Copy, Debug)]
enum Reuse {
    None,
    SameGuard,
    OutsideGuard,
    DifferentBlock,
}

fn allocation(threads: [u32; 3], reuse: Reuse) -> NativeProgram {
    // The allocation fixture from #822, with an optional guarded reuse of v3.
    let mut words: Vec<u32> = vec![
        0x7D84_0080, // v_cmp_eq_u32 vcc, 0, v0
        0xBE82_246A, // s_and_saveexec_b64 s[2:3], vcc
        0xBF88_0003, // s_cbranch_execz +3
        0x7E02_0280, // v_mov_b32 v1, 0
        0xD834_0004,
        0x0000_0101, // ds_write_b32 v1, v1 offset:4
        0xBEFE_0402, // s_mov_b64 exec, s[2:3]
        0x3402_0082, // v_lshlrev_b32 v1, 2, v0
        0xD834_0010,
        0x0000_0001, // ds_write_b32 v1, v0 offset:16
        0xBF8C_C07F, // s_waitcnt lgkmcnt(0)
        0xBF8A_0000, // s_barrier
        0x7D88_0000, // v_cmp_gt_u32 vcc, s0, v0
        0xBE82_246A, // s_and_saveexec_b64 s[2:3], vcc
        0xBF88_001B, // s_cbranch_execz +27
        0xD8D8_0010,
        0x0200_0001, // ds_read_b32 v2, v1 offset:16
        0xBF8C_C07F, // s_waitcnt lgkmcnt(0)
        0xBE90_147E, // s_ff1_i32_b64 s16, exec
        0xBE8E_047E, // s_mov_b64 s[14:15], exec
        0xD765_0003,
        0x0001_00C1, // v_mbcnt_lo_u32_b32 v3, -1, 0
        0xD766_0004,
        0x0002_06C1, // v_mbcnt_hi_u32_b32 v4, -1, v3
        0xD765_0003,
        0x0001_007E, // v_mbcnt_lo_u32_b32 v3, exec_lo, 0
        0xD766_0003,
        0x0002_067F, // v_mbcnt_hi_u32_b32 v3, exec_hi, v3
        0x7D24_0810, // v_cmpx_eq_i32 exec, s16, v4
        0xBE8C_100E, // s_bcnt1_i32_b64 s12, s[14:15]
        0x7E08_0280, // v_mov_b32 v4, 0
        0x7E0A_020C, // v_mov_b32 v5, s12
        0xD880_0004,
        0x0400_0504, // ds_add_rtn_u32 v4, v4, v5 offset:4
        0xBEFE_040E, // s_mov_b64 exec, s[14:15]
        0xBF8C_C07F, // s_waitcnt lgkmcnt(0)
        0x7E20_0504, // v_readfirstlane_b32 s16, v4
        0x4A06_0610, // v_add_nc_u32 v3, s16, v3
        0x3406_0682, // v_lshlrev_b32 v3, 2, v3
        0x4A04_0481, // v_add_nc_u32 v2, 1, v2
        0xE070_1000,
        0x8002_0203, // buffer_store_dword v2, v3, s[8:11], 0 offen
    ];
    let branch = words
        .iter()
        .position(|&w| w == 0xBF88_001B)
        .expect("outer skip");
    if !matches!(reuse, Reuse::None) {
        // A per-lane branch makes this predicate part of block reachability;
        // guards inside that block then correctly become None. For the guard
        // regression keep EXEC narrowed without such a branch, as in the
        // production structurizer's exec_narrowed_without_a_branch test.
        words.remove(branch);
    }
    // Reuse the prefix register before it becomes an allocated base. This is the
    // guarded-write hazard: the lanes outside EXEC still retain a wave prefix.
    let use_at = words
        .iter()
        .position(|&w| w == 0x4A06_0610)
        .expect("prefix read");
    let extra: &[u32] = match reuse {
        Reuse::None => &[],
        Reuse::SameGuard => &[0x7E06_0280], // v_mov_b32 v3, 0, under the active guard
        Reuse::OutsideGuard => &[
            0x7E06_0280,
            0xBEFE_0402, // restore EXEC before reading the partially overwritten v3
        ],
        Reuse::DifferentBlock => &[
            0x7E06_0280,
            0xBF82_0001, // s_branch over the unreachable nop into another block
            0xBF80_0000,
        ],
    };
    words.splice(use_at..use_at, extra.iter().copied());
    if matches!(reuse, Reuse::None) {
        words[branch] = 0xBF88_0000 | u32::try_from(words.len() - branch - 1).unwrap();
    }
    let mut native = native_lds64(&words, 64);
    if let StageIo::Cs(cs) = &mut native.io {
        cs.threads = threads;
    }
    native
}

fn program_of(native: &NativeProgram) -> (ir::Program, structure::Structured) {
    let p = ir::build(&native.code, native.wave64, native.vgprs).expect("synthetic IR");
    let st = structure::structure(&p).expect("synthetic structure");
    (p, st)
}

fn exact_local(native: &NativeProgram) -> HostShader {
    let (p, st) = program_of(native);
    lower::wave_local(&p, &st)
        .expect("the production classifier must accept the exact allocation idiom");
    // Test this lowering directly so a later fallback cannot mask a regression.
    let (wave, shader) = lower::with_local_waves(|| lowered_with_wave(native, &p, &HashSet::new()));
    assert_eq!(wave, Some(32), "the local route itself must produce wave32");
    shader
}

#[test]
fn full_lds_local_wave_lds_atomic_allocation_lowers_to_wave32() {
    for threads in [128, 1024] {
        let native = allocation([threads, 1, 1], Reuse::None);
        let (p, _) = program_of(&native);
        let plain = lowered_on(&native, &p, &HashSet::new(), 32);
        assert!(plain.is_err() || lowered_with_wave(&native, &p, &HashSet::new()).0 != Some(32));
        let _ = exact_local(&native);
    }
}

#[test]
fn full_lds_local_waves_refuse_two_and_three_dimensions() {
    for threads in [[32, 32, 1], [16, 16, 4]] {
        let native = allocation(threads, Reuse::None);
        let (p, _) = program_of(&native);
        let result = lower::with_local_waves(|| lowered_on(&native, &p, &HashSet::new(), 32));
        assert!(
            matches!(&result, Err(ShaderError::Unsupported { what, .. })
                if what.contains("32 KiB")),
            "{threads:?}: full LDS must be refused explicitly, never folded into an invalid wave32 mapping"
        );
    }
}

#[test]
fn local_allocation_accepts_guarded_reuse_only_in_the_same_block_and_guard() {
    use crate::ir::Reg;
    for reuse in [Reuse::SameGuard, Reuse::OutsideGuard, Reuse::DifferentBlock] {
        let native = allocation([1024, 1, 1], reuse);
        let (p, st) = program_of(&native);
        let site = |name: &str| {
            p.blocks
                .iter()
                .enumerate()
                .find_map(|(b, block)| {
                    block.insts.iter().enumerate().find_map(|(i, inst)| {
                        (inst.name() == name && inst.write(Reg::V(3)).is_some()).then_some((b, i))
                    })
                })
                .expect("v3 reuse site")
        };
        let (wb, wi) = site("v_mov_b32");
        let (rb, ri) = site("v_add_nc_u32");
        let written = st.guards[wb][wi].expect("the overwritten prefix must have an actual guard");
        let read = st.guards[rb][ri];
        match reuse {
            Reuse::SameGuard => {
                assert_eq!(wb, rb, "same-block positive control");
                assert_eq!(read, Some(written), "same-guard positive control");
                lower::wave_local(&p, &st)
                    .expect("same-block same-guard write is fresh to this read");
            }
            Reuse::OutsideGuard => {
                assert_ne!(
                    read,
                    Some(written),
                    "negative control must really change the guard"
                );
                assert!(
                    lower::wave_local(&p, &st).is_err(),
                    "{reuse:?}: mixed value must be refused"
                );
            }
            Reuse::DifferentBlock => {
                assert_ne!(wb, rb, "negative control must really change the block");
                assert!(
                    lower::wave_local(&p, &st).is_err(),
                    "{reuse:?}: mixed value must be refused"
                );
            }
            Reuse::None => unreachable!(),
        }
    }
}

#[test]
fn local_lds_atomic_refuses_a_complemented_first_lane_or_wave_dependent_address() {
    let original = allocation([128, 1, 1], Reuse::None);
    for complement in [true, false] {
        let mut native = original.clone();
        let mut words: Vec<u32> = native
            .code
            .chunks_exact(4)
            .map(|w| u32::from_le_bytes(w.try_into().unwrap()))
            .collect();
        let atomic = words.iter().position(|&w| w == 0xD880_0004).unwrap();
        if complement {
            // EXEC currently selects the first lane. Flip within the previously active
            // mask (s[14:15]) so every *other* active lane would issue the reservation.
            words.insert(atomic, 0x89FE_0E7E); // s_xor_b64 exec, exec, s[14:15]
            let skip = words
                .iter_mut()
                .find(|w| **w >> 16 == 0xBF88 && **w & 0xFFFF > 3)
                .unwrap();
            *skip += 1;
        } else {
            // Both the address and the result are v3, which holds a wave prefix.
            words[atomic + 1] = 0x0300_0503;
        }
        native.code = words.into_iter().flat_map(u32::to_le_bytes).collect();
        let (p, st) = program_of(&native);
        assert!(lower::wave_local(&p, &st).is_err());
    }
}

fn lane_shader(lds: u32) -> HostShader {
    let words = [
        0xD765_0003,
        0x0001_00C1,
        0xD766_0004,
        0x0002_06C1,
        0x3404_0082,
        0xE070_1000,
        0x8002_0402,
    ];
    let mut native = native_lds64(&words, lds / 512);
    if let StageIo::Cs(cs) = &mut native.io {
        cs.threads = [128, 1, 1];
    }
    let (p, _) = program_of(&native);
    let (wave, shader) =
        lower::with_local_waves(|| lowered_with_wave(&native, &p, &HashSet::new()));
    assert_eq!(wave, Some(32));
    shader
}

#[test]
fn the_strict_full_lds_translation_stops_with_the_retryable_line() {
    // #4777's local form adds no dwords; the ladder must be able to see that and try it
    // instead of dropping the program at the first over-32 KiB translation.
    let native = allocation([1024, 1, 1], Reuse::None);
    let (p, _) = program_of(&native);
    let refused = lowered_on(&native, &p, &HashSet::new(), 32)
        .expect_err("the strict form adds its counter dword past the host's 32 KiB");
    assert!(
        matches!(&refused, ShaderError::Unsupported { what, .. } if *what == lower::LDS_PAST),
        "the retry line names the over-LDS refusal: {refused:?}"
    );
}

#[test]
fn local_waves_console_lane_keeps_upper_half_when_lds_has_room() {
    let with_room = lane_shader(512);
    let full = lane_shader(32768);
    assert_ne!(
        with_room.dxil, full.dxil,
        "keep the old halves-counter layout when it fits"
    );
}

#[test]
#[ignore = "requires a physical NVIDIA 32-lane GPU and the Windows DXIL validator"]
fn full_lds_local_allocations_and_lane_numbers_are_correct_on_nvidia() {
    use windows::Win32::Graphics::{Direct3D12::*, Dxgi::*};

    let _one = super::super::valu_tests::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let host =
        Host::new(false).expect("physical NVIDIA hardware is required, not an optional probe");
    let mut caps = D3D12_FEATURE_DATA_D3D12_OPTIONS1::default();
    // SAFETY: exact output structure size for the existing device.
    unsafe {
        host.device
            .CheckFeatureSupport(
                D3D12_FEATURE_D3D12_OPTIONS1,
                (&raw mut caps).cast(),
                std::mem::size_of_val(&caps) as u32,
            )
            .expect("wave capabilities");
    }
    // SAFETY: query the adapter that actually owns the created D3D12 device.
    let desc = unsafe {
        let factory: IDXGIFactory4 =
            CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).expect("DXGI");
        factory
            .EnumAdapterByLuid::<IDXGIAdapter1>(host.device.GetAdapterLuid())
            .expect("device adapter")
            .GetDesc1()
            .expect("adapter description")
    };
    assert_eq!(desc.VendorId, 0x10de, "NVIDIA required");
    assert_eq!(
        desc.Flags & 2,
        0,
        "software rendering cannot pass this test"
    );
    assert_eq!(
        caps.WaveLaneCountMax, 32,
        "physical waves must have 32 lanes"
    );
    let end = desc
        .Description
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(desc.Description.len());
    eprintln!(
        "adapter: {} ({} lanes)",
        String::from_utf16_lossy(&desc.Description[..end]),
        caps.WaveLaneCountMax
    );
    // The tree's GPU tests validate when `dxil.dll` is present and run without it.
    let mut validator =
        validator::Validator::load(validator::Validator::default_path().as_deref()).ok();

    for threads in [128u32, 1024] {
        let mut shader = exact_local(&allocation([threads, 1, 1], Reuse::None));
        if let Some(v) = validator.as_mut() {
            v.validate(&mut shader.dxil)
                .expect("validate exact local-wave DXIL");
        }
        let (root, pso) = host
            .compute_pipeline(&shader)
            .expect("real GPU must create the PSO");
        for active in [1, 31, 32, 33, 75, threads] {
            for _ in 0..4 {
                let mut data = vec![0; shader.user_data_dwords().max(1) as usize];
                for u in &shader.user_data {
                    if let (RootType::Constants, 0, 0) = (u.root, u.slot, u.dword) {
                        data[u.index as usize] = active;
                    }
                }
                let out = host
                    .dispatch(
                        &root,
                        &pso,
                        &Dispatch {
                            roots: vec![(0, Root::Constants(data))],
                            views: &[View::RawUav(threads)],
                            samplers: &[],
                            groups: [1, 1, 1],
                        },
                    )
                    .expect("numeric allocation dispatch");
                let mut got = out[0][..active as usize].to_vec();
                got.sort_unstable();
                assert_eq!(
                    got,
                    (1..=active).collect::<Vec<_>>(),
                    "unique IDs: {active}/{threads}"
                );
                assert!(out[0][active as usize..threads as usize]
                    .iter()
                    .all(|&x| x == 0));
            }
        }
    }
    for lds in [512, 32768] {
        let mut shader = lane_shader(lds);
        if let Some(v) = validator.as_mut() {
            v.validate(&mut shader.dxil)
                .expect("validate lane-number DXIL");
        }
        let (root, pso) = host.compute_pipeline(&shader).expect("lane-number PSO");
        let out = host
            .dispatch(
                &root,
                &pso,
                &Dispatch {
                    roots: vec![(
                        0,
                        Root::Constants(vec![0; shader.user_data_dwords().max(1) as usize]),
                    )],
                    views: &[View::RawUav(128)],
                    samplers: &[],
                    groups: [1, 1, 1],
                },
            )
            .expect("numeric lane-number dispatch");
        for (thread, &lane) in out[0][..128].iter().enumerate() {
            assert_eq!(lane, thread as u32 % 64, "thread {thread}, {lds} bytes LDS");
        }
    }
    eprintln!("LOCAL_LDS_NUMERIC_OK: 128/1024 threads; 48 allocation dispatches; 2 lane layouts; NVIDIA/32");
}
