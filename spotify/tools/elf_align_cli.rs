use std::fs;
use std::process;

fn main() {
    let mut input_path: Option<String> = None;
    let mut output_path: Option<String> = None;
    let mut args = std::env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--input" => {
                input_path = args.next();
            }
            "--output" => {
                output_path = args.next();
            }
            _ => {
                eprintln!("Unknown argument: {arg}");
                eprintln!("Usage: elf_align_cli --input <path> --output <path>");
                process::exit(2);
            }
        }
    }

    let (Some(input), Some(output)) = (input_path, output_path) else {
        eprintln!("Usage: elf_align_cli --input <path> --output <path>");
        process::exit(2);
    };

    let raw = match fs::read(&input) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("Failed to read input '{input}': {err}");
            process::exit(1);
        }
    };

    let aligned = elf_align_lib::align_elf_16k_if_needed(&raw);
    let out_bytes = aligned.as_deref().unwrap_or(&raw);

    if let Err(err) = fs::write(&output, out_bytes) {
        eprintln!("Failed to write output '{output}': {err}");
        process::exit(1);
    }
}
