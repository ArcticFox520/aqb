use std::fs;
use std::path::PathBuf;

use aqb_document::DocumentEngineOptions;
use aqb_infrastructure::bootstrap::bootstrap_runtime;
use aqb_infrastructure::engines::resolve_document_engine_options;
use aqb_infrastructure::paths::DataPaths;
use aqb_infrastructure::portable::{
    resolve_data_root, resolve_desktop_data_root, resolve_server_data_root, PORTABLE_FLAG,
};
use tempfile::tempdir;

#[test]
fn portable_flag_separates_desktop_and_server_roots_and_respects_overrides() {
    let temp = tempdir().expect("tempdir");
    let exe_dir = temp.path().join("bin");
    fs::create_dir_all(&exe_dir).expect("exe dir");
    let default_root = temp.path().join("system-default");
    let env_root = temp.path().join("env-root");
    let explicit_root = temp.path().join("explicit-root");

    // No portable flag: platform default is used.
    assert_eq!(
        resolve_desktop_data_root(default_root.clone(), None, Some(&exe_dir)),
        default_root
    );
    assert_eq!(
        resolve_server_data_root(default_root.clone(), None, Some(&exe_dir)),
        default_root
    );

    fs::write(exe_dir.join(PORTABLE_FLAG), b"portable").expect("portable flag");
    let desktop = resolve_desktop_data_root(default_root.clone(), None, Some(&exe_dir));
    let server = resolve_server_data_root(default_root.clone(), None, Some(&exe_dir));
    assert_eq!(desktop, exe_dir.join("aqb-data").join("desktop"));
    assert_eq!(server, exe_dir.join("aqb-data").join("server"));
    assert_ne!(desktop, server);

    // Environment override wins over portable mode.
    assert_eq!(
        resolve_desktop_data_root(default_root.clone(), Some(env_root.clone()), Some(&exe_dir)),
        env_root
    );
    assert_eq!(
        resolve_server_data_root(default_root.clone(), Some(env_root.clone()), Some(&exe_dir)),
        env_root
    );

    // Explicit caller override wins over everything.
    assert_eq!(
        resolve_data_root(
            Some(explicit_root.clone()),
            Some(env_root),
            default_root,
            Some(&exe_dir),
            "desktop",
        ),
        explicit_root
    );
}

#[test]
fn engine_resolution_prefers_env_then_bundled_then_defaults() {
    let temp = tempdir().expect("tempdir");
    let exe_dir = temp.path().join("bin");
    fs::create_dir_all(&exe_dir).expect("exe dir");

    let defaults = resolve_document_engine_options(|_| None, Some(&exe_dir));
    assert_eq!(defaults.tesseract_cmd, "tesseract");
    assert_eq!(defaults.poppler_dir, None);
    assert_eq!(defaults.default_ocr_languages, "chi_sim+eng");

    let engines = exe_dir.join("engines");
    fs::create_dir_all(engines.join("poppler")).expect("poppler dir");
    let bundled_tesseract = engines.join(format!("tesseract{}", std::env::consts::EXE_SUFFIX));
    fs::write(&bundled_tesseract, b"stub").expect("bundled tesseract");
    let bundled = resolve_document_engine_options(|_| None, Some(&exe_dir));
    assert_eq!(
        bundled.tesseract_cmd,
        bundled_tesseract.to_string_lossy().to_string()
    );
    assert_eq!(bundled.poppler_dir, Some(engines.join("poppler")));
    assert_eq!(bundled.default_ocr_languages, "chi_sim+eng");

    let env_tesseract = temp.path().join("custom-tesseract");
    let env_poppler = temp.path().join("custom-poppler");
    let overridden = resolve_document_engine_options(
        |key| match key {
            "AQB_NEXT_TESSERACT_CMD" => Some("  env-tesseract  ".to_owned()),
            "AQB_NEXT_POPPLER_DIR" => Some(env_poppler.to_string_lossy().to_string()),
            "AQB_NEXT_OCR_LANGUAGES" => Some("eng+osd".to_owned()),
            _ => None,
        },
        Some(&exe_dir),
    );
    assert_eq!(overridden.tesseract_cmd, "env-tesseract");
    assert_eq!(overridden.poppler_dir, Some(env_poppler));
    assert_eq!(overridden.default_ocr_languages, "eng+osd");
    let _ = env_tesseract;
    let _: DocumentEngineOptions = overridden;
}

#[tokio::test]
async fn portable_server_root_bootstraps_inside_the_executable_directory() {
    let temp = tempdir().expect("tempdir");
    let exe_dir = temp.path().join("portable-bin");
    fs::create_dir_all(&exe_dir).expect("exe dir");
    fs::write(exe_dir.join(PORTABLE_FLAG), b"portable").expect("portable flag");
    let default_root = temp.path().join("system-default");
    let root = resolve_server_data_root(default_root.clone(), None, Some(&exe_dir));
    assert_eq!(root, exe_dir.join("aqb-data").join("server"));
    let runtime = bootstrap_runtime(DataPaths::new(root.clone()))
        .await
        .expect("bootstrap portable runtime");
    assert!(root.join("data").join("aqb.db").is_file());
    assert!(
        !default_root.exists(),
        "portable mode must not touch system default"
    );
    let _ = runtime;
    assert!(PathBuf::from(&root).starts_with(&exe_dir));
}
