use super::super::validator::Validator;
use super::{Parts, lower};
use crate::native::{
    ComputeIo, HwStage, NativeProgram, ResourceType, RootParam, RootType, StageIo, UsedResource,
};
use crate::{io, ir, resource, structure};

#[test]
fn shared_store_emits_packed_and_float_writes() {
    let words: [u32; 24] = [
        0xBE82_0300, 0xBE83_0380,
        0x7E00_0280, 0x7E02_0280,
        0xBF06_8000, 0xBF84_0009,
        0xF40C_0201, 0xFA00_0000,
        0x7E0C_02FF, 0x7F80_0000,
        0x3806_0C81,
        0x7E08_0303, 0x7E0A_0303, 0x7E0C_0303,
        0xBF82_0006,
        0xF40C_0201, 0xFA00_0020,
        0x7E06_02F2, 0x7E08_0280, 0x7E0A_02F0, 0x7E0C_0280,
        0xF020_1F08, 0x0002_0300,
        0xBF81_0000,
    ];
    let native = NativeProgram {
        stage: HwStage::Cs,
        wave64: false,
        vgprs: 32,
        layout: vec![RootParam {
            root: RootType::Table,
            table_offset_dwords: 0,
            sgprs: 1,
            base_register: 0,
            user_data: 0,
            slot: 0,
        }],
        used: vec![UsedResource {
            kind: ResourceType::Uav,
            root: RootType::Table,
            table_offset_dwords: 0,
            lower_bound: 0,
            stride: 0,
            dwords: 8,
            user_data: 0,
            slot: 0,
        }],
        io: StageIo::Cs(ComputeIo {
            rsrc2: 2,
            threads: [1, 1, 1],
        }),
        code: words.into_iter().flat_map(u32::to_le_bytes).collect(),
    };
    let p = ir::build(&native.code, native.wave64, native.vgprs).unwrap();
    let st = structure::structure(&p).unwrap();
    let io = io::raise(&p, &native).unwrap();
    let res = resource::track(&p, &native.layout, native.stage, Some(&st)).unwrap();
    let mut shader = lower(&Parts {
        native: &native,
        p: &p,
        st: &st,
        io: &io,
        res: &res,
        inputs: Vec::new(),
        outputs: Vec::new(),
        prims: Vec::new(),
        mesh_stride: 0,
    })
    .unwrap();
    assert_eq!(shader.image_store_types, [true, true]);
    if let Some(path) = Validator::default_path() {
        Validator::load(Some(&path))
            .unwrap()
            .validate(&mut shader.dxil)
            .unwrap();
    }
}
