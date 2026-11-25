use std::path::Path;
use std::thread;

use tempfile::TempDir;
use universal_recorder::{
    encoder::discovery::probe_startup,
    storage::AppPaths,
    utils::{com::ComMtaGuard, types::EncoderStatus},
};

#[test]
fn bundled_binaries_probe_reports_real_versions_and_software_encoders() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let paths = AppPaths::resolve_with_exe_dir(manifest_dir)
        .expect("bundled bin/ffmpeg.exe and bin/ffprobe.exe must resolve in workspace");

    let handle = thread::Builder::new()
        .name("ffmpeg-discovery-mta-test".to_string())
        .spawn(move || {
            let _mta = ComMtaGuard::enter_mta().expect("enter COM MTA on worker thread");
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("build multi-thread tokio runtime");

            runtime.block_on(probe_startup(paths.ffmpeg_exe(), paths.ffprobe_exe()))
        })
        .expect("spawn MTA test thread");

    let report = handle.join().expect("join MTA test thread");

    assert!(
        report.fatal_error.is_none(),
        "unexpected fatal discovery error: {:?}",
        report.fatal_error
    );

    let ffmpeg_ver = report
        .ffmpeg_version
        .as_deref()
        .expect("ffmpeg_version should be populated");
    let ffprobe_ver = report
        .ffprobe_version
        .as_deref()
        .expect("ffprobe_version should be populated");

    assert!(
        ffmpeg_ver.contains("9.0.2"),
        "expected bundled ffmpeg 9.0.2, got: {ffmpeg_ver}"
    );
    assert!(
        ffprobe_ver.contains("9.0.2"),
        "expected bundled ffprobe 9.0.2, got: {ffprobe_ver}"
    );

    assert_eq!(report.encoders.len(), 15, "expected all 15 v1 encoders");

    for required_id in ["libx264", "libx265", "aac", "libopus"] {
        let cap = report
            .encoders
            .iter()
            .find(|enc| enc.id == required_id)
            .unwrap_or_else(|| panic!("missing encoder capability entry for {required_id}"));
        assert_eq!(
            cap.status,
            EncoderStatus::Available,
            "expected {required_id} to be Available, got {:?} ({:?})",
            cap.status,
            cap.diagnostic
        );
    }

    for cap in &report.encoders {
        if cap.status == EncoderStatus::Unavailable {
            assert!(
                cap.diagnostic
                    .as_deref()
                    .is_some_and(|d| !d.trim().is_empty()),
                "Unavailable encoder '{}' must include a non-empty diagnostic",
                cap.id
            );
        }
    }
}

#[test]
fn missing_bundled_binaries_fail_without_path_fallback() {
    let temp = TempDir::new().expect("create temp dir");
    let err = AppPaths::resolve_with_exe_dir(temp.path())
        .expect_err("missing bin/ must fail even if system PATH has ffmpeg");
    let err_msg = err.to_string();
    assert!(
        err_msg.contains("ffmpeg.exe"),
        "expected FfmpegNotFound error, got: {err_msg}"
    );

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("build tokio runtime");
    let missing_ffmpeg = temp.path().join("bin").join("ffmpeg.exe");
    let missing_ffprobe = temp.path().join("bin").join("ffprobe.exe");
    let report = runtime.block_on(probe_startup(&missing_ffmpeg, &missing_ffprobe));

    assert!(
        report.fatal_error.is_some(),
        "probe_startup must report fatal_error when bundled binaries are missing"
    );
    assert!(
        report
            .encoders
            .iter()
            .all(|enc| enc.status != EncoderStatus::Available),
        "missing binaries must report zero Available encoders"
    );
}

#[test]
fn probe_startup_runs_without_system_path_env() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let expected_bin = manifest_dir.join("bin");
    let paths = AppPaths::resolve_with_exe_dir(manifest_dir).expect("resolve bundled paths");

    assert!(
        paths.ffmpeg_exe().starts_with(&expected_bin),
        "ffmpeg_exe must resolve strictly under <exe_dir>/bin, got: {}",
        paths.ffmpeg_exe().display()
    );
    assert!(
        paths.ffprobe_exe().starts_with(&expected_bin),
        "ffprobe_exe must resolve strictly under <exe_dir>/bin, got: {}",
        paths.ffprobe_exe().display()
    );

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("build tokio runtime");
    let report = runtime.block_on(probe_startup(paths.ffmpeg_exe(), paths.ffprobe_exe()));

    assert_eq!(report.ffmpeg_path, paths.ffmpeg_exe());
    assert_eq!(report.ffprobe_path, paths.ffprobe_exe());
    assert!(report.fatal_error.is_none());
    assert!(
        report
            .encoders
            .iter()
            .any(|enc| enc.id == "libx264" && enc.status == EncoderStatus::Available),
        "direct executable-relative probe must succeed without consulting PATH"
    );
}
