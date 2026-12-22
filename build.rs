use std::{fs, path::Path};

fn main() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let themes = manifest.join("themes");
    println!("cargo:rerun-if-changed={}", themes.display());

    let mut entries = Vec::new();
    if let Ok(read) = fs::read_dir(&themes) {
        let mut files: Vec<_> = read
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect();
        files.sort();
        for path in files {
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            let path = path.canonicalize().unwrap_or(path);
            entries.push(format!(
                "({name:?}, include_str!({:?}))",
                path.display().to_string()
            ));
        }
    }

    let out = format!(
        "pub static BUILTIN_THEMES: &[(&str, &str)] = &[\n{},\n];\n",
        entries.join(",\n")
    );
    let target = Path::new(&std::env::var("OUT_DIR").unwrap()).join("builtin_themes.rs");
    fs::write(target, out).unwrap();
}
