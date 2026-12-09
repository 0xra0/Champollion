//! Champollion PEX decompiler — CLI port of `Champollion/main.cpp`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use clap::{Arg, ArgAction, Command};
use decompiler::{PscCoder, PscCoderOptions};
use pex::{Binary, ScriptType};

pub const VERSION_STRING: &str = "Champollion PEX decompiler v1.3.2";

struct Params {
    output_assembly: bool,
    output_comment: bool,
    write_header: bool,
    parallel: bool,
    trace_decompilation: bool,
    dump_tree: bool,
    recreate_dir_structure: bool,
    decompile_debug_funcs: bool,
    recursive: bool,
    verbose: bool,
    print_info: bool,
    print_compile_time: bool,
    debug_line_comment: bool,
    assembly_dir: PathBuf,
    papyrus_dir: PathBuf,
    parent_dir: PathBuf,
    inputs: Vec<PathBuf>,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            output_assembly: false,
            output_comment: false,
            write_header: false,
            parallel: false,
            trace_decompilation: false,
            dump_tree: true,
            recreate_dir_structure: false,
            decompile_debug_funcs: false,
            recursive: false,
            verbose: false,
            print_info: false,
            print_compile_time: false,
            debug_line_comment: true,
            assembly_dir: std::env::current_dir().unwrap_or_default(),
            papyrus_dir: std::env::current_dir().unwrap_or_default(),
            parent_dir: PathBuf::new(),
            inputs: Vec::new(),
        }
    }
}

fn build_command() -> Command {
    Command::new("champollion")
        .version(VERSION_STRING)
        .about(VERSION_STRING)
        .arg(Arg::new("asm").short('a').long("asm")
            .num_args(0..=1).default_missing_value("")
            .value_name("DIR")
            .help("If defined, output assembly file(s) to this directory"))
        .arg(Arg::new("psc").short('p').long("psc").value_name("DIR")
            .help("Name of the output dir for psc decompilation"))
        .arg(Arg::new("recursive").short('r').long("recursive")
            .action(ArgAction::SetTrue)
            .help("Recursively scan directories for pex files"))
        .arg(Arg::new("recreate-subdirs").short('s').long("recreate-subdirs")
            .action(ArgAction::SetTrue)
            .help("Recreates directory structure for script in root of output directory (Fallout 4 only, default false)"))
        .arg(Arg::new("comment").short('c').long("comment")
            .action(ArgAction::SetTrue)
            .help("Output assembly in comments of the decompiled psc file"))
        .arg(Arg::new("header").short('e').long("header")
            .action(ArgAction::SetTrue)
            .help("Write header to decompiled psc file"))
        .arg(Arg::new("threaded").short('t').long("threaded")
            .action(ArgAction::SetTrue)
            .help("Run decompilation in parallel mode"))
        .arg(Arg::new("trace").short('g').long("trace")
            .action(ArgAction::SetTrue)
            .help("Trace the decompilation and output results to rebuild log"))
        .arg(Arg::new("no-dump-tree").long("no-dump-tree")
            .action(ArgAction::SetTrue)
            .help("Do not dump tree for each node during decompilation tracing (requires --trace)"))
        .arg(Arg::new("debug-funcs").short('d').long("debug-funcs")
            .action(ArgAction::SetTrue)
            .help("Decompile debug and compiler-generated functions (default false)"))
        .arg(Arg::new("no-debug-line").long("no-debug-line")
            .action(ArgAction::SetTrue)
            .help("Do not comment with debug info line numbers on script lines (default false)"))
        .arg(Arg::new("print-info").short('i').long("print-info")
            .action(ArgAction::SetTrue)
            .help("Print header info from the specified PEX file(s) and exit"))
        .arg(Arg::new("print-compile-time").long("print-compile-time")
            .action(ArgAction::SetTrue)
            .help("Print the compile time of the script in format of {filename}: {time_integer} and exit"))
        .arg(Arg::new("verbose").short('v').long("verbose")
            .action(ArgAction::SetTrue)
            .help("Verbose output"))
        .arg(Arg::new("input").num_args(..).value_name("INPUT")
            .help("Name of the input file"))
}

/// Expand input paths like the C++ `glob::rglob` plus directory handling.
fn collect_inputs(matches: &clap::ArgMatches, params: &mut Params) {
    if let Some(inputs) = matches.get_many::<String>("input") {
        let patterns: Vec<String> = inputs.map(|s| s.to_string()).collect();
        for pattern in &patterns {
            let path = Path::new(pattern);
            if path.is_dir() {
                params.inputs.push(path.to_path_buf());
            } else if path.exists() {
                params.inputs.push(path.to_path_buf());
            } else {
                // Try glob expansion.
                let mut matched = false;
                if let Ok(entries) = glob::glob(pattern) {
                    for entry in entries.flatten() {
                        if entry.is_file() {
                            params.inputs.push(entry);
                            matched = true;
                        }
                    }
                }
                if !matched {
                    println!("{} doesn't exists, skipping", pattern);
                }
            }
        }
    }
}

struct ProcessResults {
    output: Vec<String>,
    is_starfield: bool,
    failed: bool,
}

impl Default for ProcessResults {
    fn default() -> Self {
        ProcessResults { output: Vec::new(), is_starfield: false, failed: false }
    }
}

fn format_ctime(t: i64) -> String {
    // ctime()-style: "Www Mmm dd hh:mm:ss yyyy" in local time.
    if let Some(dt) = chrono::DateTime::from_timestamp(t, 0) {
        let local = dt.with_timezone(&chrono::Local);
        local.format("%a %b %e %H:%M:%S %Y").to_string()
    } else {
        String::new()
    }
}

fn process_file(file: &Path, params: &Params) -> ProcessResults {
    let mut result = ProcessResults::default();
    let pex = match read_and_sort(file) {
        Ok(pex) => pex,
        Err(ex) => {
            result
                .output
                .push(format!("ERROR: {} : {}", file.display(), ex));
            result.failed = true;
            return result;
        }
    };
    result.is_starfield = pex.game_type() == ScriptType::StarfieldScript;

    if params.print_info {
        let game_type = match pex.game_type() {
            ScriptType::SkyrimScript => "Skyrim",
            ScriptType::Fallout4Script => "Fallout 4",
            ScriptType::StarfieldScript => "Starfield",
            _ => "Unknown",
        };
        let header = &pex.header;
        result.output.push(format!("Script:             {}", file.display()));
        result.output.push(format!("  Game:             {}", game_type));
        result.output.push(format!(
            "  Game Version:     {}.{}",
            header.major_version, header.minor_version
        ));
        result.output.push(format!("  GameID:           {}", header.game_id));
        let time = header.compilation_time;
        result.output.push(format!(
            "  Compilation Time: {} ({}) ",
            time,
            format_ctime(time)
        ));
        result.output.push(format!("  Source File:      {}", header.source_file_name));
        result.output.push(format!("  User Name:        {}", header.user_name));
        result
            .output
            .push(format!("  Computer Name:    {}\n", header.computer_name));
        return result;
    }

    if params.print_compile_time {
        result
            .output
            .push(format!("{}: {}", file.display(), pex.header.compilation_time));
        return result;
    }

    if params.output_assembly {
        let asm_file_name = file.with_extension("pas");
        let asm_file = params.assembly_dir.join(
            asm_file_name
                .file_name()
                .map(|n| n.to_os_string())
                .unwrap_or_default(),
        );
        let content = decompiler::asm::disassemble(&pex).join("\n");
        match std::fs::write(&asm_file, content) {
            Ok(_) => {
                result.output.push(format!(
                    "{} dissassembled to {}",
                    file.display(),
                    asm_file.display()
                ));
            }
            Err(ex) => {
                result.output.push(format!(
                    "ERROR: {} : {}",
                    file.display(),
                    ex
                ));
                result.failed = true;
                let _ = std::fs::remove_file(&asm_file);
            }
        }
        return result;
    }

    let mut dir_structure = PathBuf::new();
    if params.recreate_dir_structure
        && matches!(
            pex.game_type(),
            ScriptType::Fallout4Script | ScriptType::StarfieldScript
        )
        && !pex.objects.is_empty()
    {
        let script_path = pex.objects[0].name.as_string(&pex.string_table).replace(':', "/");
        // remove_filename(): keep the directory part only.
        let p = Path::new(&script_path);
        dir_structure = p.parent().unwrap_or(Path::new("")).to_path_buf();
    } else if !params.parent_dir.as_os_str().is_empty() {
        if let Ok(rel) = file.strip_prefix(&params.parent_dir) {
            if let Some(parent) = rel.parent() {
                dir_structure = parent.to_path_buf();
            }
        }
    }

    let basedir = if !dir_structure.as_os_str().is_empty() {
        let d = params.papyrus_dir.join(&dir_structure);
        let _ = std::fs::create_dir_all(&d);
        d
    } else {
        params.papyrus_dir.clone()
    };

    let file_name = file.with_extension("psc");
    let file_name = file_name
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    let psc_file = basedir.join(file_name);

    let options = PscCoderOptions {
        comment_asm: params.output_comment,
        write_header: params.write_header,
        trace_decompilation: params.trace_decompilation,
        dump_tree: params.dump_tree,
        write_debug_funcs: params.decompile_debug_funcs,
        print_debug_line_no: params.debug_line_comment,
        trace_dir: params.papyrus_dir.display().to_string(),
    };

    match decompiler::decompile_pex(&pex, options) {
        Ok(lines) => match std::fs::write(&psc_file, lines.join("\n") + "\n") {
            Ok(_) => {
                result
                    .output
                    .push(format!("{} decompiled to {}", file.display(), psc_file.display()));
            }
            Err(ex) => {
                result.output.push(format!(
                    "ERROR: {} : Failed to open {} for writing ({})",
                    file.display(),
                    psc_file.display(),
                    ex
                ));
                result.failed = true;
                let _ = std::fs::remove_file(&psc_file);
            }
        },
        Err(ex) => {
            result
                .output
                .push(format!("ERROR: {} : {}", file.display(), ex));
            result.failed = true;
            let _ = std::fs::remove_file(&psc_file);
        }
    }
    result
}

fn read_and_sort(path: &Path) -> Result<Binary, pex::PexError> {
    let mut pex = pex::reader::read_file(path)?;
    pex.sort();
    Ok(pex)
}

static COUNT_FILES: AtomicUsize = AtomicUsize::new(0);
static FAILED_FILES: AtomicUsize = AtomicUsize::new(0);
static PRINT_STARFIELD_WARNING: AtomicBool = AtomicBool::new(false);

fn process_result(result: &ProcessResults, params: &Params) {
    COUNT_FILES.fetch_add(1, Ordering::SeqCst);
    if !PRINT_STARFIELD_WARNING.load(Ordering::SeqCst) && result.is_starfield {
        PRINT_STARFIELD_WARNING.store(true, Ordering::SeqCst);
    }
    if result.failed {
        FAILED_FILES.fetch_add(1, Ordering::SeqCst);
        for line in &result.output {
            eprintln!("{}", line);
        }
    } else if params.verbose || params.print_info || params.print_compile_time {
        for line in &result.output {
            println!("{}", line);
        }
    }
}

fn main() {
    let matches = build_command().get_matches();
    let mut params = Params::default();

    params.output_comment = matches.get_flag("comment");
    params.write_header = matches.get_flag("header");
    params.parallel = matches.get_flag("threaded");
    params.trace_decompilation = matches.get_flag("trace");
    params.dump_tree = params.trace_decompilation && !matches.get_flag("no-dump-tree");
    params.recursive = matches.get_flag("recursive");
    params.recreate_dir_structure = matches.get_flag("recreate-subdirs");
    params.decompile_debug_funcs = matches.get_flag("debug-funcs");
    params.print_info = matches.get_flag("print-info");
    params.print_compile_time = matches.get_flag("print-compile-time");
    params.debug_line_comment = !matches.get_flag("no-debug-line");
    params.verbose = matches.get_flag("verbose");

    if !params.print_info {
        if let Some(dir) = matches.get_one::<String>("psc") {
            params.papyrus_dir = PathBuf::from(dir);
            if !params.papyrus_dir.exists() {
                if let Err(ex) = std::fs::create_dir_all(&params.papyrus_dir) {
                    println!("{}", ex);
                    std::process::exit(1);
                }
            } else if !params.papyrus_dir.is_dir() {
                println!("{} is not a directory", params.papyrus_dir.display());
                std::process::exit(1);
            }
        }
        if let Some(dir) = matches.get_one::<String>("asm") {
            params.output_assembly = true;
            if !dir.is_empty() {
                params.assembly_dir = PathBuf::from(dir);
                if !params.assembly_dir.exists() {
                    let _ = std::fs::create_dir_all(&params.assembly_dir);
                } else if !params.assembly_dir.is_dir() {
                    println!("{} is not a directory", params.assembly_dir.display());
                    std::process::exit(1);
                }
            }
        }
    }

    collect_inputs(&matches, &mut params);
    if params.inputs.is_empty() {
        println!("No input file given");
        std::process::exit(1);
    }

    let start = std::time::Instant::now();
    if !params.parallel || params.print_info || params.print_compile_time {
        for path in &params.inputs {
            if params.recursive && path.is_dir() {
                params.parent_dir = path.clone();
                collect_dir_recursive(path, &params);
            } else if path.is_dir() {
                params.parent_dir = PathBuf::new();
                collect_dir(path, &params);
            } else {
                params.parent_dir = PathBuf::new();
                process_result(&process_file(path, &params), &params);
            }
        }
    } else {
        use rayon::prelude::*;
        let mut jobs: Vec<PathBuf> = Vec::new();
        for path in &params.inputs {
            if params.recursive && path.is_dir() {
                params.parent_dir = path.clone();
                push_dir_recursive(path, &mut jobs);
            } else if path.is_dir() {
                params.parent_dir = PathBuf::new();
                push_dir(path, &mut jobs);
            } else {
                params.parent_dir = PathBuf::new();
                jobs.push(path.clone());
            }
        }
        // Params are read-only during processing; share via reference.
        let results: Vec<ProcessResults> = jobs
            .par_iter()
            .map(|p| process_file(p, &params))
            .collect();
        for result in &results {
            process_result(result, &params);
        }
    }

    let count = COUNT_FILES.load(Ordering::SeqCst);
    let failed = FAILED_FILES.load(Ordering::SeqCst);
    println!(
        "{} files processed in {:.6} s",
        count,
        start.elapsed().as_secs_f64()
    );
    if failed > 0 {
        println!("{} files failed to decompile.", failed);
    }
    if count > 0 && count != failed {
        if params.output_assembly {
            println!("Disassembled scripts written to {}", params.assembly_dir.display());
        }
        println!(
            "Decompiled scripts written to {}\n",
            params.papyrus_dir.display()
        );
    }

    if PRINT_STARFIELD_WARNING.load(Ordering::SeqCst) {
        println!("********************* STARFIELD PRELIMINARY SYNTAX WARNING *********************");
        println!("The syntax for new features in Starfield (Guard, TryGuard, GetMatchingStructs) is not yet known.");
        println!("Decompiled Starfield scripts use guessed-at syntax for these features.");
        println!("This syntax should be considered as experimental, unstable, and subject to change.\n");
        println!("The proper syntax will only be known when the Creation Kit comes out in early 2024.");
        println!("If you are using decompiled scripts as the basis for mods, please be aware of this,");
        println!("and be prepared to update your scripts when the final syntax is known.\n");
        println!(
            "The lines in the decompiled scripts which contain this guessed-at syntax are"
        );
        println!(
            "marked with a comment beginning with '{}'.",
            decompiler::coder::WARNING_COMMENT_PREFIX
        );
        println!("********************* STARFIELD PRELIMINARY SYNTAX WARNING *********************");
    }
}

fn collect_dir(dir: &Path, params: &Params) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && is_pex(&path) {
                process_result(&process_file(&path, params), params);
            }
        }
    }
}

fn collect_dir_recursive(dir: &Path, params: &Params) {
    if let Ok(entries) = walkdir(dir) {
        for path in entries {
            if path.is_file() && is_pex(&path) {
                process_result(&process_file(&path, params), params);
            }
        }
    }
}

fn push_dir(dir: &Path, jobs: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && is_pex(&path) {
                jobs.push(path);
            }
        }
    }
}

fn push_dir_recursive(dir: &Path, jobs: &mut Vec<PathBuf>) {
    for path in walkdir(dir).unwrap_or_default() {
        if path.is_file() && is_pex(&path) {
            jobs.push(path);
        }
    }
}

fn walkdir(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d)?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push(path);
            }
        }
    }
    Ok(out)
}

fn is_pex(path: &Path) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().eq_ignore_ascii_case("pex"))
        .unwrap_or(false)
}
