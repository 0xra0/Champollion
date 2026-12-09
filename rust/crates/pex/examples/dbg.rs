fn main() {
    let data = std::fs::read("/tmp/test_hello.pex").unwrap();
    let binary = match pex::reader::FileReader::new(&data).read() {
        Ok(b) => b,
        Err(e) => { println!("read error: {}", e); return; }
    };
    println!("read ok: {} objects", binary.objects.len());
    for obj in &binary.objects {
        println!("obj {}", obj.name.as_string(&binary.string_table));
        for state in &obj.states {
            println!("  state '{}', {} functions", state.name.as_string(&binary.string_table), state.functions.len());
            for f in &state.functions {
                println!("    fn {} instrs {}", f.name.as_string(&binary.string_table), f.instructions.len());
            }
        }
    }
    let options = decompiler::PscCoderOptions::default();
    match decompiler::decompile_pex(&binary, options) {
        Ok(lines) => for l in lines { println!("{}", l); },
        Err(e) => println!("DECOMP ERROR: {}", e),
    }
}
