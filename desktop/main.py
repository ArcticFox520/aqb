"""AQB Windows desktop launcher and PyInstaller entry point."""
from __future__ import annotations
import os, socket, subprocess, sys, time, urllib.error, urllib.request
from pathlib import Path

def _dispatch_frozen_command() -> None:
    args = sys.argv[1:]
    if args and args[0] == "--aqb-server":
        from app.run import main
        raise SystemExit(main(args[1:]))
    if args and args[0] == "--aqb-worker":
        from app.worker import main
        raise SystemExit(main())

def _project_root() -> Path:
    if getattr(sys, "frozen", False):
        return Path(getattr(sys, "_MEIPASS")).resolve()
    return Path(__file__).resolve().parents[1]

def _data_root() -> Path:
    base = Path(os.environ.get("LOCALAPPDATA") or Path.home() / "AppData" / "Local")
    return base / "AQB"

def _free_loopback_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])

def _wait_for_server(url: str, process: subprocess.Popen, timeout: float = 90) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"AQB 服务进程提前退出，退出码：{process.returncode}")
        try:
            request = urllib.request.Request(url, headers={"User-Agent": "AQB-Desktop"})
            with urllib.request.urlopen(request, timeout=1) as response:
                if response.status < 500:
                    return
        except (OSError, urllib.error.URLError):
            time.sleep(0.35)
    raise TimeoutError("AQB 服务启动超时，请检查本地日志。")

def run_desktop() -> int:
    try:
        from PySide6.QtCore import QLockFile, QStandardPaths, QUrl
        from PySide6.QtWidgets import QApplication, QMessageBox, QMainWindow
        from PySide6.QtWebEngineWidgets import QWebEngineView
    except Exception as exc:
        raise RuntimeError("桌面运行组件缺失，请重新安装 AQB。") from exc

    root, data_root = _project_root(), _data_root()
    (data_root / "logs").mkdir(parents=True, exist_ok=True)
    (data_root / "data").mkdir(parents=True, exist_ok=True)
    os.environ["AQB_DATA_DIR"] = str(data_root / "data")
    os.environ["AQB_HOST"] = "127.0.0.1"
    os.environ.setdefault("AQB_LOG_LEVEL", "INFO")

    app = QApplication(sys.argv[:1])
    app.setApplicationName("AQB")
    app.setOrganizationName("ArcticFox520")
    lock_path = Path(QStandardPaths.writableLocation(QStandardPaths.StandardLocation.TempLocation)) / "aqb-desktop.lock"
    lock = QLockFile(str(lock_path))
    if not lock.tryLock(100):
        QMessageBox.information(None, "AQB 已在运行", "AQB 桌面版已经启动。")
        return 0

    port = _free_loopback_port()
    os.environ["AQB_PORT"] = str(port)
    log_path = data_root / "logs" / "desktop-bootstrap.log"
    log_file = log_path.open("a", encoding="utf-8", buffering=1)
    if getattr(sys, "frozen", False):
        command = [sys.executable, "--aqb-server", "--host", "127.0.0.1", "--port", str(port)]
    else:
        command = [sys.executable, "-m", "app.run", "--host", "127.0.0.1", "--port", str(port)]
    creationflags = getattr(subprocess, "CREATE_NO_WINDOW", 0) if os.name == "nt" else 0
    server = subprocess.Popen(command, cwd=str(root / "backend"), env=os.environ.copy(),
                              stdin=subprocess.DEVNULL, stdout=log_file, stderr=subprocess.STDOUT,
                              creationflags=creationflags)

    window = QMainWindow()
    window.setWindowTitle("AQB 智能题库")
    window.resize(1440, 920)
    view = QWebEngineView(window)
    window.setCentralWidget(view)

    def stop_server() -> None:
        if server.poll() is None:
            if os.name == "nt":
                # The supervisor owns a Worker child. Kill the process tree so
                # closing the desktop window cannot leave a background Worker.
                subprocess.run(
                    ["taskkill", "/PID", str(server.pid), "/T", "/F"],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    check=False,
                )
            else:
                server.terminate()
            try:
                server.wait(timeout=12)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait(timeout=5)
        log_file.close()
        lock.unlock()

    app.aboutToQuit.connect(stop_server)
    try:
        _wait_for_server(f"http://127.0.0.1:{port}/", server)
        view.setUrl(QUrl(f"http://127.0.0.1:{port}/"))
        window.show()
        return app.exec()
    except Exception as exc:
        stop_server()
        QMessageBox.critical(None, "AQB 启动失败", f"{exc}\n\n日志位置：{log_path}")
        return 1

if __name__ == "__main__":
    if getattr(sys, "frozen", False):
        _dispatch_frozen_command()
    raise SystemExit(run_desktop())
