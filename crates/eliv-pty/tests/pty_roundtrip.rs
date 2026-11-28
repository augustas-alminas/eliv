use eliv_core::SpawnSpec;
use eliv_pty::PtyManager;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[tokio::test]
async fn spawns_real_pty_captures_output_and_reports_exit() {
    let mgr = PtyManager::new(65_536);

    #[cfg(windows)]
    let (program, args) = (
        PathBuf::from("cmd.exe"),
        vec![
            "/c".to_string(),
            "echo".to_string(),
            "ELIV_PTY_OK".to_string(),
        ],
    );
    #[cfg(not(windows))]
    let (program, args) = (
        PathBuf::from("/bin/sh"),
        vec!["-c".to_string(), "echo ELIV_PTY_OK".to_string()],
    );

    let spec = SpawnSpec {
        program,
        args,
        cwd: std::env::current_dir().expect("cwd"),
        env: BTreeMap::new(),
        env_remove: Vec::new(),
        assigned_native_id: None,
    };

    let exited = Arc::new(Mutex::new(None::<i32>));
    let exited_cb = Arc::clone(&exited);
    let (done_tx, done_rx) = tokio::sync::oneshot::channel();
    let done_tx = Arc::new(Mutex::new(Some(done_tx)));

    mgr.spawn("test-pty-1".to_string(), &spec, 80, 24, move |info| {
        *exited_cb.lock().expect("lock") = Some(info.exit_code);
        if let Some(tx) = done_tx.lock().expect("lock").take() {
            let _ = tx.send(info.exit_code);
        }
    })
    .expect("spawn pty");

    let mut collected = Vec::new();
    if let Some(mut att) = mgr.attach("test-pty-1") {
        collected.extend_from_slice(&att.snapshot);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            if String::from_utf8_lossy(&collected).contains("ELIV_PTY_OK") {
                break;
            }
            match tokio::time::timeout(Duration::from_millis(200), att.rx.recv()).await {
                Ok(Ok(chunk)) => {
                    if chunk.windows(4).any(|w| w == b"\x1b[6n") {
                        let _ = mgr.write("test-pty-1", b"\x1b[1;1R");
                    }
                    collected.extend_from_slice(&chunk);
                }
                Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => break,
                _ => {}
            }
        }
    }

    let text = String::from_utf8_lossy(&collected).into_owned();
    let code = tokio::time::timeout(Duration::from_secs(5), done_rx)
        .await
        .unwrap_or_else(|_| panic!("pty did not exit in time; output so far: {text:?}"))
        .expect("channel recv");
    assert_eq!(code, 0);
    assert_eq!(*exited.lock().expect("lock"), Some(0));

    assert!(
        text.contains("ELIV_PTY_OK"),
        "expected ELIV_PTY_OK in PTY output, got: {text:?}"
    );
}

#[tokio::test]
async fn unattached_pty_auto_answers_conpty_dsr_and_exits() {
    let mgr = PtyManager::new(65_536);

    #[cfg(windows)]
    let (program, args) = (
        PathBuf::from("cmd.exe"),
        vec![
            "/c".to_string(),
            "echo".to_string(),
            "ELIV_BG_OK".to_string(),
        ],
    );
    #[cfg(not(windows))]
    let (program, args) = (
        PathBuf::from("/bin/sh"),
        vec!["-c".to_string(), "echo ELIV_BG_OK".to_string()],
    );

    let spec = SpawnSpec {
        program,
        args,
        cwd: std::env::current_dir().expect("cwd"),
        env: BTreeMap::new(),
        env_remove: Vec::new(),
        assigned_native_id: None,
    };

    let (done_tx, done_rx) = tokio::sync::oneshot::channel();
    let done_tx = Arc::new(Mutex::new(Some(done_tx)));

    mgr.spawn("test-pty-bg".to_string(), &spec, 80, 24, move |info| {
        if let Some(tx) = done_tx.lock().expect("lock").take() {
            let _ = tx.send(info.exit_code);
        }
    })
    .expect("spawn pty");

    let code = tokio::time::timeout(Duration::from_secs(5), done_rx)
        .await
        .expect("unattached pty should not block on ConPTY DSR")
        .expect("channel recv");
    assert_eq!(code, 0);
}

#[tokio::test]
async fn pty_strips_removed_env_vars_in_child_process() {
    // Pick a benign inherited variable that is guaranteed to exist in the test runner
    // without mutating process-global state.
    #[cfg(windows)]
    let target_var = ["COMPUTERNAME", "USERNAME", "OS"]
        .into_iter()
        .find(|k| std::env::var_os(k).is_some())
        .expect("expected a standard Windows env var");
    #[cfg(not(windows))]
    let target_var = ["HOME", "USER", "SHELL"]
        .into_iter()
        .find(|k| std::env::var_os(k).is_some())
        .expect("expected a standard POSIX env var");

    let mgr = PtyManager::new(65_536);

    #[cfg(windows)]
    let (program, args) = (
        PathBuf::from("cmd.exe"),
        vec![
            "/c".to_string(),
            format!("if defined {target_var} (echo STILL_SET) else (echo SCRUBBED_OK)"),
        ],
    );
    #[cfg(not(windows))]
    let (program, args) = (
        PathBuf::from("/bin/sh"),
        vec![
            "-c".to_string(),
            format!("if [ -n \"${{{target_var}+x}}\" ]; then echo STILL_SET; else echo SCRUBBED_OK; fi"),
        ],
    );

    let spec = SpawnSpec {
        program,
        args,
        cwd: std::env::current_dir().expect("cwd"),
        env: BTreeMap::new(),
        env_remove: vec![target_var.to_string()],
        assigned_native_id: None,
    };

    let (done_tx, done_rx) = tokio::sync::oneshot::channel();
    let done_tx = Arc::new(Mutex::new(Some(done_tx)));

    mgr.spawn("test-pty-scrub".to_string(), &spec, 80, 24, move |info| {
        if let Some(tx) = done_tx.lock().expect("lock").take() {
            let _ = tx.send(info.exit_code);
        }
    })
    .expect("spawn pty");

    let mut collected = Vec::new();
    if let Some(mut att) = mgr.attach("test-pty-scrub") {
        collected.extend_from_slice(&att.snapshot);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while tokio::time::Instant::now() < deadline {
            let s = String::from_utf8_lossy(&collected);
            if s.contains("SCRUBBED_OK") || s.contains("STILL_SET") {
                break;
            }
            match tokio::time::timeout(Duration::from_millis(200), att.rx.recv()).await {
                Ok(Ok(chunk)) => {
                    if chunk.windows(4).any(|w| w == b"\x1b[6n") {
                        let _ = mgr.write("test-pty-scrub", b"\x1b[1;1R");
                    }
                    collected.extend_from_slice(&chunk);
                }
                Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => break,
                _ => {}
            }
        }
    }

    let code = tokio::time::timeout(Duration::from_secs(5), done_rx)
        .await
        .expect("pty should exit")
        .expect("channel recv");
    assert_eq!(code, 0);

    let text = String::from_utf8_lossy(&collected);
    assert!(
        text.contains("SCRUBBED_OK") && !text.contains("STILL_SET"),
        "expected {target_var} to be scrubbed in child, got: {text:?}"
    );
}
