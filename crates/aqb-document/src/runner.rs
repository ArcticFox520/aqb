use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::process::Command;

const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandErrorKind {
    NotFound,
    Timeout,
    Cancelled,
    Io,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandError {
    pub kind: CommandErrorKind,
    pub message: String,
}

impl CommandError {
    pub fn not_found(program: impl Into<String>) -> Self {
        let program = program.into();
        Self {
            kind: CommandErrorKind::NotFound,
            message: format!("未找到外部程序: {program}"),
        }
    }

    pub fn timeout() -> Self {
        Self {
            kind: CommandErrorKind::Timeout,
            message: "外部命令执行超时".to_owned(),
        }
    }

    pub fn cancelled() -> Self {
        Self {
            kind: CommandErrorKind::Cancelled,
            message: "外部命令已取消".to_owned(),
        }
    }

    pub fn io(program: &str, error: impl std::fmt::Display) -> Self {
        Self {
            kind: CommandErrorKind::Io,
            message: format!("执行外部命令失败（{program}）: {error}"),
        }
    }

    pub const fn kind(&self) -> CommandErrorKind {
        self.kind
    }
}

#[async_trait]
pub trait CommandRunner: Send + Sync {
    async fn run(
        &self,
        program: &str,
        args: &[String],
        timeout: Duration,
        cancel: Arc<AtomicBool>,
    ) -> Result<CommandOutput, CommandError>;
}

#[derive(Debug, Default)]
pub struct RealCommandRunner;

impl RealCommandRunner {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl CommandRunner for RealCommandRunner {
    async fn run(
        &self,
        program: &str,
        args: &[String],
        timeout: Duration,
        cancel: Arc<AtomicBool>,
    ) -> Result<CommandOutput, CommandError> {
        if cancel.load(Ordering::SeqCst) {
            return Err(CommandError::cancelled());
        }

        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let child = command.spawn().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                CommandError::not_found(program)
            } else {
                CommandError::io(program, error)
            }
        })?;

        let timeout = if timeout.is_zero() {
            Duration::from_millis(1)
        } else {
            timeout
        };
        let wait = tokio::time::timeout(timeout, child.wait_with_output());
        tokio::pin!(wait);

        tokio::select! {
            biased;
            () = wait_for_cancel(cancel) => Err(CommandError::cancelled()),
            result = &mut wait => match result {
                Err(_) => Err(CommandError::timeout()),
                Ok(Err(error)) => Err(CommandError::io(program, error)),
                Ok(Ok(output)) => Ok(CommandOutput {
                    success: output.status.success(),
                    stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                }),
            },
        }
    }
}

async fn wait_for_cancel(cancel: Arc<AtomicBool>) {
    loop {
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        tokio::time::sleep(CANCEL_POLL_INTERVAL).await;
    }
}
