//! Collects every string the interface asks a translation for, so that a test can demand an English text for each,
//! and gives the executable its icon and version information.

use std::path::{Path, PathBuf};

fn collect(dir: &Path, keys: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, keys);
        } else if path.extension().is_some_and(|e| e == "rs") {
            println!("cargo:rerun-if-changed={}", path.display());
            let text = std::fs::read_to_string(&path).unwrap();
            let mut rest = text.as_str();
            while let Some(at) = rest.find("t!(\"") {
                // not `format!("`, `assert!("`, `print!("`...: the macro's name is exactly `t`
                let named_t = at == 0 || !rest.as_bytes()[at - 1].is_ascii_alphanumeric() && rest.as_bytes()[at - 1] != b'_';
                rest = &rest[at + 4..];
                let Some(end) = rest.find('"') else { break };
                // a key with an escape in it would need unescaping here; none has one
                if named_t && !rest[..end].contains(char::from(92u8)) {
                    keys.push(rest[..end].to_owned());
                }
                rest = &rest[end..];
            }
        }
    }
}

/// `locales/<code>.json` (UI translations, `{"<id>": "text"}`) embedded as `LOCALES: &[(code, json)]`, sorted by code.
/// Files starting with "_" are not locales. A static, not a const: a const would be written out again where it is used.
fn locales(out: &Path) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut found: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| {
            let code = p.file_stem()?.to_str()?.to_string();
            (!code.starts_with('_')).then_some((code, p))
        })
        .collect();
    found.sort();
    let mut text = String::from("pub static LOCALES: &[(&str, &str)] = &[\n");
    for (code, path) in &found {
        text += &format!("    ({code:?}, include_str!({:?})),\n", path.display().to_string());
    }
    text += "];\n";
    std::fs::write(out.join("locales.rs"), text).unwrap();
}

/// The icon (id 1 is the one GPUI gives its windows) and the version block. The .rc is written next to a copy of the
/// icon and names it by a relative path: the resource compiler does not read a path with non-ASCII letters in it.
fn resources(out: &Path) {
    println!("cargo:rerun-if-changed=assets/rustyeq.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    std::fs::copy("assets/rustyeq.ico", out.join("rustyeq.ico")).unwrap();
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let commas = format!("{},0", version.replace('.', ","));
    let rc = [
        "1 ICON \"rustyeq.ico\"".to_owned(),
        "1 VERSIONINFO".to_owned(),
        format!("FILEVERSION {commas}"),
        format!("PRODUCTVERSION {commas}"),
        "FILEOS 0x40004".to_owned(),
        "FILETYPE 0x1".to_owned(),
        "BEGIN".to_owned(),
        "  BLOCK \"StringFileInfo\"".to_owned(),
        "  BEGIN".to_owned(),
        "    BLOCK \"041F04B0\"".to_owned(),
        "    BEGIN".to_owned(),
        "      VALUE \"FileDescription\", \"rustyeq\"".to_owned(),
        "      VALUE \"CompanyName\", \"Gelen Medya\"".to_owned(),
        "      VALUE \"ProductName\", \"rustyeq\"".to_owned(),
        format!("      VALUE \"FileVersion\", \"{version}\""),
        format!("      VALUE \"ProductVersion\", \"{version}\""),
        "      VALUE \"OriginalFilename\", \"rustyeq.exe\"".to_owned(),
        "      VALUE \"InternalName\", \"rustyeq\"".to_owned(),
        "    END".to_owned(),
        "  END".to_owned(),
        "  BLOCK \"VarFileInfo\"".to_owned(),
        "  BEGIN".to_owned(),
        "    VALUE \"Translation\", 0x041F, 0x04B0".to_owned(),
        "  END".to_owned(),
        "END".to_owned(),
    ]
    .join("\r\n");
    let path = out.join("rustyeq.rc");
    std::fs::write(&path, rc).unwrap();
    embed_resource::compile(&path, embed_resource::NONE).manifest_optional().expect("embed resources");
}

fn main() {
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut keys = Vec::new();
    collect(Path::new("src"), &mut keys);
    keys.sort();
    keys.dedup();
    let list: String = keys.iter().map(|k| format!("    {k:?},\n")).collect();
    std::fs::write(out.join("keys.rs"), format!("pub static ALL_KEYS: &[&str] = &[\n{list}];\n")).unwrap();
    locales(&out);
    resources(&out);
}
