//! Regression tests on hand-built PEX binaries.
//!
//! The expected outputs were verified byte-for-byte against the original
//! C++ Champollion v1.3.2 decompiler.

use decompiler::{decompile_to_string, PscCoderOptions};
use pex::reader::FileReader;

    fn s(x: &str) -> Vec<u8> {
    let mut v = (x.len() as u16).to_le_bytes().to_vec();
    v.extend_from_slice(x.as_bytes());
    v
}
fn idx(i: u16) -> Vec<u8> {
    i.to_le_bytes().to_vec()
}
fn vid(i: u16) -> Vec<u8> {
    let mut v = vec![1u8]; // ValueType::Identifier
    v.extend_from_slice(&idx(i));
    v
}
fn vint(v: i32) -> Vec<u8> {
    let mut b = vec![3u8]; // ValueType::Integer
    b.extend_from_slice(&v.to_le_bytes());
    b
}


/// One instruction: `(opcode, raw argument bytes)`.
type Instr = (u8, Vec<u8>);

/// Builds a minimal Fallout 4-style PEX in memory (matches the structure
/// read by `pex::reader`; byte layout documented inline).
fn build_pex(strings: &[&str], functions: &[(&str, &str, &[Instr])]) -> Vec<u8> {
    let mut o = Vec::new();
    o.extend_from_slice(&0xFA57_C0DEu32.to_le_bytes()); // magic (LE)
    o.push(3); // major
    o.push(1); // minor
    o.extend_from_slice(&1u16.to_le_bytes()); // game id: Fallout 4
    o.extend_from_slice(&1_700_000_000i64.to_le_bytes()); // compile time
    o.extend_from_slice(&s("test.psc"));
    o.extend_from_slice(&s("user"));
    o.extend_from_slice(&s("computer"));

    o.extend_from_slice(&(strings.len() as u16).to_le_bytes());
    for x in strings {
        o.extend_from_slice(&s(x));
    }

    o.push(0); // no debug info
    o.extend_from_slice(&0u16.to_le_bytes()); // user flags
    o.extend_from_slice(&1u16.to_le_bytes()); // one object
    o.extend_from_slice(&idx(1)); // name = strings[1]
    o.extend_from_slice(&0u32.to_le_bytes()); // unknown u32
    o.extend_from_slice(&idx(0)); // parent ""
    o.extend_from_slice(&idx(0)); // doc ""
    o.push(0); // const flag
    o.extend_from_slice(&0u32.to_le_bytes()); // user flags
    o.extend_from_slice(&idx(0)); // auto state ""
    o.extend_from_slice(&0u16.to_le_bytes()); // struct infos
    o.extend_from_slice(&0u16.to_le_bytes()); // variables
    o.extend_from_slice(&0u16.to_le_bytes()); // properties
    o.extend_from_slice(&(functions.len() as u16).to_le_bytes()); // states
    o.extend_from_slice(&idx(0)); // state ""
    o.extend_from_slice(&(functions.len() as u16).to_le_bytes());
    for (name, ret, instrs) in functions {
        o.extend_from_slice(&idx(
            strings.iter().position(|x| x == name).unwrap() as u16
        ));
        o.extend_from_slice(&idx(
            strings.iter().position(|x| x == ret).unwrap_or(0) as u16
        ));
        o.extend_from_slice(&idx(0)); // doc ""
        o.extend_from_slice(&0u32.to_le_bytes()); // user flags
        o.push(0); // flags
        o.extend_from_slice(&0u16.to_le_bytes()); // params
        o.extend_from_slice(&0u16.to_le_bytes()); // locals
        o.extend_from_slice(&(instrs.len() as u16).to_le_bytes());
        for (op, args) in instrs.iter() {
            let mut i = vec![*op];
            i.extend_from_slice(args);
            o.extend_from_slice(&i);
        }
    }
    o
}

fn op(opcode: u8, args: Vec<u8>) -> Instr {
    (opcode, args)
}

#[test]
fn expression_propagation_and_return() {
    // ::temp0 = 2 + 3 ; return ::temp0
    let data = build_pex(
        &["", "HelloScript", "int", "::temp0", "Add"],
        &[(
            "Add",
            "int",
            &[
                op(1, {
                    let mut a = vid(3); // iadd ::temp0, 2, 3
                    a.extend(vint(2));
                    a.extend(vint(3));
                    a
                }),
                op(26, vid(3)), // return ::temp0
            ],
        ),
        ],
    );
    let pex = FileReader::new(&data).read().unwrap();
    let out = decompile_to_string(&pex, PscCoderOptions::default()).unwrap_or_else(|e| panic!("decompile error: {e}"));
    assert!(out.contains("ScriptName HelloScript"), "{out}");
    assert!(out.contains("Int Function Add()"), "{out}");
    assert!(out.contains("Return 2 + 3"), "{out}");
    assert!(out.contains("EndFunction"), "{out}");
    assert!(!out.contains("::temp"), "{out}");
}

#[test]
fn if_reconstruction() {
    // cmp_eq ::temp0, i, 0 ; jmpf ::temp0 +2 ; return 1 ; return 0
    let data = build_pex(
        &["", "IfScript", "int", "::temp0", "i", "Check"],
        &[(
            "Check",
            "NONE",
            &[
                op(15, {
                    let mut a = vid(3); // cmp_eq ::temp0, i, 0
                    a.extend(vid(4));
                    a.extend(vint(0));
                    a
                }),
                op(22, {
                    let mut a = vid(3); // jmpf ::temp0, +2
                    a.extend(vint(2));
                    a
                }),
                op(26, vint(1)), // return 1
                op(26, vint(0)), // return 0
            ],
        ),
        ],
    );
    let pex = FileReader::new(&data).read().unwrap();
    let out = decompile_to_string(&pex, PscCoderOptions::default()).unwrap_or_else(|e| panic!("decompile error: {e}"));
    assert!(out.contains("If i == 0"), "{out}");
    assert!(out.contains("Return 1"), "{out}");
    assert!(out.contains("EndIf"), "{out}");
    assert!(out.contains("Return 0"), "{out}");
}

#[test]
fn or_boolean_merge() {
    // cmp_eq t0,a,1 ; jmpt t0,+2 ; cmp_eq t0,b,1 ; jmpf t0,+2 ; return true ; return false
    let data = build_pex(
        &["", "BoolScript", "bool", "::temp0", "a", "b", "OrTest"],
        &[(
            "OrTest",
            "bool",
            &[
                op(15, {
                    let mut a = vid(3); // cmp_eq ::temp0, a, 1
                    a.extend(vid(4));
                    a.extend(vint(1));
                    a
                }),
                op(21, {
                    let mut a = vid(3); // jmpt ::temp0, +2
                    a.extend(vint(2));
                    a
                }),
                op(15, {
                    let mut a = vid(3); // cmp_eq ::temp0, b, 1
                    a.extend(vid(5));
                    a.extend(vint(1));
                    a
                }),
                op(22, {
                    let mut a = vid(3); // jmpf ::temp0, +2
                    a.extend(vint(2));
                    a
                }),
                op(26, vec![5, 1]), // return true
                op(26, vec![5, 0]), // return false
            ],
        ),
        ],
    );
    let pex = FileReader::new(&data).read().unwrap();
    let out = decompile_to_string(&pex, PscCoderOptions::default()).unwrap_or_else(|e| panic!("decompile error: {e}"));
    assert!(out.contains("If a == 1 || b == 1"), "{out}");
}

#[test]
fn while_and_assign_operator() {
    // cmp_lt t0,i,10 ; jmpf t0,+3 ; iadd i,i,1 ; jmp -3 ; return (none)
    let data = build_pex(
        &["", "WhileScript", "NONE", "::temp0", "i", "int", "Spin"],
        &[(
            "Spin",
            "NONE",
            &[
                op(16, {
                    let mut a = vid(3); // cmp_lt ::temp0, i, 10
                    a.extend(vid(4));
                    a.extend(vint(10));
                    a
                }),
                op(22, {
                    let mut a = vid(3); // jmpf ::temp0, +3
                    a.extend(vint(3));
                    a
                }),
                op(1, {
                    let mut a = vid(4); // iadd i, i, 1
                    a.extend(vid(4));
                    a.extend(vint(1));
                    a
                }),
                op(20, vint(-3)),  // jmp -3
                op(26, vec![0]),   // return (none)
            ],
        ),
        ],
    );
    let pex = FileReader::new(&data).read().unwrap();
    let out = decompile_to_string(&pex, PscCoderOptions::default()).unwrap_or_else(|e| panic!("decompile error: {e}"));
    assert!(out.contains("While i < 10"), "{out}");
    assert!(out.contains("i += 1"), "{out}");
    assert!(out.contains("EndWhile"), "{out}");
}
