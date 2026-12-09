#!/usr/bin/env python3
"""
Chromecast Voice Dictation Daemon
Standalone speech-to-text service listening to ATVVoice BLE microphone signals
and providing a session D-Bus interface for desktop-wide voice typing.
"""

import os
import sys
import time
import signal
import shutil
import logging
import tempfile
import threading
import subprocess
import ctypes
from pathlib import Path

# Compatibility fix for faster-whisper with PyAV >= 19.0.0 (metadata_errors argument removed)
try:
    import av
    _orig_av_open = av.open
    def _compat_av_open(*args, **kwargs):
        kwargs.pop("metadata_errors", None)
        return _orig_av_open(*args, **kwargs)
    av.open = _compat_av_open
except Exception:
    pass

# Load config from config.toml (with XDG user config support)
def get_config_path() -> Path:
    if "PILOT_CONFIG" in os.environ:
        return Path(os.environ["PILOT_CONFIG"])
    if "CHROMECAST_REMOTE_CONFIG" in os.environ:
        return Path(os.environ["CHROMECAST_REMOTE_CONFIG"])
    pilot_cfg = Path.home() / ".config" / "pilot" / "config.toml"
    legacy_cfg = Path.home() / ".config" / "chromecast-remote" / "config.toml"

    # Automatically migrate legacy config to pilot
    if not pilot_cfg.exists() and legacy_cfg.exists():
        try:
            pilot_cfg.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(legacy_cfg, pilot_cfg)
            return pilot_cfg
        except Exception:
            pass

    if pilot_cfg.exists():
        return pilot_cfg
    if legacy_cfg.exists():
        return legacy_cfg
    dev_cfg = Path(__file__).parent / "config.toml"
    if dev_cfg.exists():
        return dev_cfg
    sys_cfg = Path("/usr/share/pilot/config.toml")
    if sys_cfg.exists():
        try:
            pilot_cfg.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(sys_cfg, pilot_cfg)
            return pilot_cfg
        except Exception:
            return sys_cfg
    return pilot_cfg

CONFIG_FILE = get_config_path()

def load_voice_config():
    if sys.version_info >= (3, 11):
        import tomllib
    else:
        import tomli as tomllib
    cfg_path = get_config_path()
    if cfg_path.exists():
        with open(cfg_path, "rb") as f:
            cfg = tomllib.load(f)
            return cfg.get("voice", {})
    return {}

# Dynamic preloader for NVIDIA CUDA runtime libraries (e.g. libcublas) with RTLD_GLOBAL
def _preload_cuda_libraries():
    search_dirs = set()
    try:
        import site
        if hasattr(site, "getsitepackages"):
            for p in site.getsitepackages():
                search_dirs.add(Path(p))
        if hasattr(site, "getusersitepackages"):
            usp = site.getusersitepackages()
            if isinstance(usp, str):
                search_dirs.add(Path(usp))
    except Exception:
        pass

    for p in sys.path:
        if p:
            try:
                search_dirs.add(Path(p))
            except Exception:
                pass

    # Check local venv relative to this file
    base = Path(__file__).resolve().parent
    for venv_path in [base / "venv", base.parent / "venv"]:
        if venv_path.exists():
            for sp in venv_path.glob("lib*/python*/site-packages"):
                search_dirs.add(sp)

    # Check Flatpak /app paths
    for app_sp in Path("/app").glob("lib*/python*/site-packages"):
        search_dirs.add(app_sp)

    cuda_lib_dirs = []
    for sp in search_dirs:
        if not sp.is_dir():
            continue
        for nvd in sp.glob("nvidia/*/lib"):
            if nvd.is_dir():
                cuda_lib_dirs.append(str(nvd))
                # Sort so helper libs like cublasLt load before cublas
                so_files = sorted(nvd.glob("*.so*"), key=lambda f: ("cublasLt" not in f.name, f.name))
                for so in so_files:
                    try:
                        ctypes.CDLL(str(so), mode=ctypes.RTLD_GLOBAL)
                    except Exception:
                        pass

    if cuda_lib_dirs:
        existing_ld = os.environ.get("LD_LIBRARY_PATH", "")
        new_ld = ":".join(cuda_lib_dirs + ([existing_ld] if existing_ld else []))
        os.environ["LD_LIBRARY_PATH"] = new_ld

try:
    _preload_cuda_libraries()
except Exception:
    pass


import evdev
from evdev import ecodes, UInput

logging.basicConfig(
    level=logging.INFO,
    format="[%(asctime)s] [Voice %(levelname)s] %(message)s",
    datefmt="%H:%M:%S"
)
logger = logging.getLogger("VoiceDaemon")

CHAR_MAP = {
    'a': (ecodes.KEY_A, False), 'b': (ecodes.KEY_B, False), 'c': (ecodes.KEY_C, False),
    'd': (ecodes.KEY_D, False), 'e': (ecodes.KEY_E, False), 'f': (ecodes.KEY_F, False),
    'g': (ecodes.KEY_G, False), 'h': (ecodes.KEY_H, False), 'i': (ecodes.KEY_I, False),
    'j': (ecodes.KEY_J, False), 'k': (ecodes.KEY_K, False), 'l': (ecodes.KEY_L, False),
    'm': (ecodes.KEY_M, False), 'n': (ecodes.KEY_N, False), 'o': (ecodes.KEY_O, False),
    'p': (ecodes.KEY_P, False), 'q': (ecodes.KEY_Q, False), 'r': (ecodes.KEY_R, False),
    's': (ecodes.KEY_S, False), 't': (ecodes.KEY_T, False), 'u': (ecodes.KEY_U, False),
    'v': (ecodes.KEY_V, False), 'w': (ecodes.KEY_W, False), 'x': (ecodes.KEY_X, False),
    'y': (ecodes.KEY_Y, False), 'z': (ecodes.KEY_Z, False),
    'A': (ecodes.KEY_A, True),  'B': (ecodes.KEY_B, True),  'C': (ecodes.KEY_C, True),
    'D': (ecodes.KEY_D, True),  'E': (ecodes.KEY_E, True),  'F': (ecodes.KEY_F, True),
    'G': (ecodes.KEY_G, True),  'H': (ecodes.KEY_H, True),  'I': (ecodes.KEY_I, True),
    'J': (ecodes.KEY_J, True),  'K': (ecodes.KEY_K, True),  'L': (ecodes.KEY_L, True),
    'M': (ecodes.KEY_M, True),  'N': (ecodes.KEY_N, True),  'O': (ecodes.KEY_O, True),
    'P': (ecodes.KEY_P, True),  'Q': (ecodes.KEY_Q, True),  'R': (ecodes.KEY_R, True),
    'S': (ecodes.KEY_S, True),  'T': (ecodes.KEY_T, True),  'U': (ecodes.KEY_U, True),
    'V': (ecodes.KEY_V, True),  'W': (ecodes.KEY_W, True),  'X': (ecodes.KEY_X, True),
    'Y': (ecodes.KEY_Y, True),  'Z': (ecodes.KEY_Z, True),
    '0': (ecodes.KEY_0, False), '1': (ecodes.KEY_1, False), '2': (ecodes.KEY_2, False),
    '3': (ecodes.KEY_3, False), '4': (ecodes.KEY_4, False), '5': (ecodes.KEY_5, False),
    '6': (ecodes.KEY_6, False), '7': (ecodes.KEY_7, False), '8': (ecodes.KEY_8, False),
    '9': (ecodes.KEY_9, False), ' ': (ecodes.KEY_SPACE, False),
    '!': (ecodes.KEY_1, True),  '@': (ecodes.KEY_2, True),  '#': (ecodes.KEY_3, True),
    '$': (ecodes.KEY_4, True),  '%': (ecodes.KEY_5, True),  '^': (ecodes.KEY_6, True),
    '&': (ecodes.KEY_7, True),  '*': (ecodes.KEY_8, True),  '(': (ecodes.KEY_9, True),
    ')': (ecodes.KEY_0, True),  '-': (ecodes.KEY_MINUS, False), '_': (ecodes.KEY_MINUS, True),
    '=': (ecodes.KEY_EQUAL, False), '+': (ecodes.KEY_EQUAL, True),
    '[': (ecodes.KEY_LEFTBRACE, False), '{': (ecodes.KEY_LEFTBRACE, True),
    ']': (ecodes.KEY_RIGHTBRACE, False), '}': (ecodes.KEY_RIGHTBRACE, True),
    ';': (ecodes.KEY_SEMICOLON, False), ':': (ecodes.KEY_SEMICOLON, True),
    "'": (ecodes.KEY_APOSTROPHE, False), '"': (ecodes.KEY_APOSTROPHE, True),
    ',': (ecodes.KEY_COMMA, False), '<': (ecodes.KEY_COMMA, True),
    '.': (ecodes.KEY_DOT, False), '>': (ecodes.KEY_DOT, True),
    '/': (ecodes.KEY_SLASH, False), '?': (ecodes.KEY_SLASH, True),
    '`': (ecodes.KEY_GRAVE, False), '~': (ecodes.KEY_GRAVE, True),
    '\\': (ecodes.KEY_BACKSLASH, False), '|': (ecodes.KEY_BACKSLASH, True),
    '\n': (ecodes.KEY_ENTER, False), '\t': (ecodes.KEY_TAB, False),
}

def create_uinput_typist():
    for attempt in range(10):
        try:
            # Instantiate full keyboard device without restricted key mapping so
            # udev recognizes it as ID_INPUT_KEYBOARD=1 for Wayland compositors (like GNOME Mutter)
            ui = UInput(name="Voice Dictation Typist")
            logger.info("Initialized virtual UInput typist device.")
            return ui
        except Exception as e:
            logger.warning(f"UInput creation attempt {attempt+1} failed: {e}. Retrying...")
            time.sleep(0.5)
    logger.error("Could not create UInput device. Voice typing requires /dev/uinput access.")
    return None

class VoiceDaemon:
    def __init__(self):
        self.config = load_voice_config()
        self.enabled = self.config.get("enabled", True)
        self.model_name = self.config.get("model", "medium.en")
        self.min_duration = self.config.get("min_duration_sec", 0.35)
        self.device = self.config.get("device", "cuda")
        self.compute_type = self.config.get("compute_type", "float16")
        self.auto_spacing = self.config.get("auto_spacing", True)

        self.uinput = create_uinput_typist()
        self.model = None
        self.model_loading = False
        self.model_load_error = None
        self.record_process = None
        self.record_wav_path = None
        self.record_start_time = 0.0
        self.record_seq = 0
        self.temp_dir = tempfile.gettempdir()
        self.lock = threading.Lock()
        self.transcribe_lock = threading.Lock()
        self.dbus_bus = None
        self.dbus_loop = None
        self.is_running = True

        signal.signal(signal.SIGINT, self._handle_signal)
        signal.signal(signal.SIGTERM, self._handle_signal)

        # Automatically terminate if parent process exits (prevents VRAM accumulation)
        try:
            libc = ctypes.CDLL("libc.so.6")
            libc.prctl(1, signal.SIGTERM)
        except Exception:
            pass

        if self.enabled:
            threading.Thread(target=self._load_model, daemon=True).start()
            threading.Thread(target=self._run_dbus_service, daemon=True).start()

    def _handle_signal(self, signum, frame):
        logger.info(f"Signal {signum} received. Stopping Voice Daemon...")
        self.is_running = False
        with self.lock:
            if self.record_process:
                try:
                    self.record_process.kill()
                except Exception:
                    pass
        sys.exit(0)

    def _verify_model_cuda(self):
        """Warm up and verify CUDA inference works to detect missing libraries immediately."""
        import numpy as np
        dummy_audio = np.zeros(16000, dtype=np.float32)
        list(self.model.transcribe(dummy_audio, beam_size=1)[0])

    def _load_model(self):
        try:
            self.model_loading = True
            self.model_load_error = None
            logger.info(f"Loading Whisper model '{self.model_name}' on {self.device} ({self.compute_type})...")
            from faster_whisper import WhisperModel
            t0 = time.time()

            def _init(device: str, compute_type: str, local_only: bool):
                kwargs = {
                    "device": device,
                    "compute_type": compute_type,
                    "local_files_only": local_only,
                }
                if device != "cuda":
                    kwargs["cpu_threads"] = 6
                return WhisperModel(self.model_name, **kwargs)

            try:
                self.model = _init(self.device, self.compute_type, local_only=True)
                if self.device == "cuda":
                    self._verify_model_cuda()
                logger.info(f"Loaded cached Whisper model '{self.model_name}' on {self.device} in {time.time() - t0:.2f}s.")
            except Exception as e:
                err_str = str(e).lower()
                if self.device == "cuda" and any(k in err_str for k in ["libcublas", "cuda", "cublas", "out of memory"]):
                    logger.warning(f"CUDA initialization failed ({e}); falling back to CPU (int8)...")
                    self.device = "cpu"
                    self.compute_type = "int8"
                    self.model = _init("cpu", "int8", local_only=True)
                    logger.info(f"Loaded cached Whisper model '{self.model_name}' on CPU in {time.time() - t0:.2f}s.")
                else:
                    logger.info(f"Model '{self.model_name}' not found in local cache; downloading...")
                    self.model = _init(self.device, self.compute_type, local_only=False)
                    if self.device == "cuda":
                        try:
                            self._verify_model_cuda()
                        except Exception as cuda_err:
                            logger.warning(f"CUDA initialization failed after download ({cuda_err}); falling back to CPU (int8)...")
                            self.device = "cpu"
                            self.compute_type = "int8"
                            self.model = _init("cpu", "int8", local_only=True)
                    logger.info(f"Downloaded and loaded Whisper model in {time.time() - t0:.2f}s.")
        except Exception as e:
            self.model_load_error = str(e)
            logger.error(f"Failed to load Whisper model: {e}")
        finally:
            self.model_loading = False

    def _shell_osd(self, icon_name: str, label: str):
        """Show a native GNOME OSD via Pilot's Shell extension if available (non-blocking, no subprocess)."""
        bus = self.dbus_bus
        loop = self.dbus_loop
        if bus is None or loop is None:
            return
        try:
            from dbus_fast import Message, MessageType

            async def _send():
                try:
                    msg = Message(
                        destination="io.github.irelandqlan.Pilot.Shell",
                        path="/io/github/irelandqlan/Pilot/Shell",
                        interface="io.github.irelandqlan.Pilot.Shell",
                        member="ShowOsd",
                        signature="ss",
                        body=[icon_name, label],
                    )
                    await bus.call(msg)
                except Exception:
                    pass

            asyncio_mod = __import__("asyncio")
            asyncio_mod.run_coroutine_threadsafe(_send(), loop)
        except Exception:
            pass

    def _cleanup_record_process_locked(self, proc, wav_path):
        if proc is not None and proc.poll() is None:
            try:
                proc.terminate()
                proc.wait(timeout=1.0)
            except Exception:
                try:
                    proc.kill()
                    proc.wait(timeout=0.5)
                except Exception:
                    pass
        if wav_path and os.path.exists(wav_path):
            try:
                os.remove(wav_path)
            except OSError:
                pass

    def start_recording(self, target_source=None):
        with self.lock:
            if self.record_process is not None:
                if self.record_process.poll() is None and (time.time() - self.record_start_time) < 60.0:
                    return
                # Previous pw-record died early or got wedged without a stop signal; recover cleanly
                logger.warning("Cleaning up stale/dead recording process before starting new recording.")
                self._cleanup_record_process_locked(self.record_process, self.record_wav_path)
                self.record_process = None
                self.record_wav_path = None

            self.record_seq += 1
            wav_path = os.path.join(
                self.temp_dir,
                f"pilot_voice_{os.getpid()}_{self.record_seq}.wav",
            )

            cmd = ["pw-record"]
            if target_source:
                cmd.extend(["--target", target_source])
            else:
                # Default to atvvoice remote mic if available
                cmd.extend(["--target", "atvvoice-chromecast-remote"])
            cmd.append(wav_path)

            logger.info("Recording voice input...")
            self.record_start_time = time.time()
            try:
                self.record_process = subprocess.Popen(
                    cmd,
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.PIPE,
                )
                self.record_wav_path = wav_path
                self._shell_osd("audio-input-microphone-symbolic", "Listening…")
            except Exception as e:
                logger.error(f"Failed to run pw-record: {e}")
                self.record_process = None
                self.record_wav_path = None

    def stop_and_transcribe(self):
        proc = None
        wav_path = None
        duration = 0.0
        with self.lock:
            if self.record_process is None:
                return
            proc = self.record_process
            wav_path = self.record_wav_path
            self.record_process = None
            self.record_wav_path = None
            duration = time.time() - self.record_start_time

        logger.info(f"Recording stopped. Duration: {duration:.2f}s")
        if proc:
            try:
                if proc.poll() is None:
                    proc.terminate()
                    proc.wait(timeout=1.0)
            except Exception:
                try:
                    proc.kill()
                    proc.wait(timeout=0.5)
                except Exception:
                    pass
            try:
                if proc.stderr is not None:
                    err_bytes = proc.stderr.read()
                    proc.stderr.close()
                    if proc.returncode not in (0, -15, None) and err_bytes:
                        logger.warning(f"pw-record stderr (rc={proc.returncode}): {err_bytes.decode('utf-8', 'replace').strip()}")
            except Exception:
                pass

        if duration < self.min_duration:
            logger.info(f"Ignored: duration ({duration:.2f}s) < threshold ({self.min_duration}s).")
            if wav_path and os.path.exists(wav_path):
                try:
                    os.remove(wav_path)
                except OSError:
                    pass
            return

        if not wav_path or not os.path.exists(wav_path) or os.path.getsize(wav_path) <= 44:
            logger.warning("Ignored: recorded WAV is missing or empty.")
            if wav_path and os.path.exists(wav_path):
                try:
                    os.remove(wav_path)
                except OSError:
                    pass
            return

        self._shell_osd("document-edit-symbolic", "Transcribing…")
        threading.Thread(target=self._transcribe_worker, args=(wav_path,), daemon=True).start()

    def _transcribe_worker(self, wav_path: str):
        if not os.path.exists(wav_path):
            return

        if self.model is None:
            if self.model_load_error:
                logger.error(f"Cannot transcribe: Whisper failed to load ({self.model_load_error}).")
            elif self.model_loading:
                logger.warning("Whisper model is still loading, please wait...")
            else:
                logger.error("Whisper model is not available.")
            try:
                os.remove(wav_path)
            except OSError:
                pass
            return

        try:
            # Audio normalization
            try:
                import wave
                import numpy as np
                with wave.open(wav_path, "rb") as wf:
                    params = wf.getparams()
                    frames = wf.readframes(wf.getnframes())
                if not frames:
                    logger.warning("Recorded WAV contains 0 audio frames.")
                    return
                samples = np.frombuffer(frames, dtype=np.int16).astype(np.float32)
                samples = samples - np.mean(samples)
                max_abs = np.max(np.abs(samples))
                if max_abs > 0:
                    samples = (samples / max_abs) * 28000.0
                with wave.open(wav_path, "wb") as wf:
                    wf.setparams(params)
                    wf.writeframes(samples.astype(np.int16).tobytes())
            except Exception as e:
                logger.warning(f"Audio cleanup warning: {e}")

            if os.environ.get("PILOT_DEBUG_AUDIO") == "1":
                debug_path = os.path.join(self.temp_dir, "pilot_debug_last_voice.wav")
                try:
                    shutil.copyfile(wav_path, debug_path)
                except Exception:
                    pass

            t0 = time.time()
            with self.transcribe_lock:
                segments, _ = self.model.transcribe(
                    wav_path,
                    beam_size=1,
                    temperature=0.0,
                    condition_on_previous_text=False,
                    vad_filter=True,
                    vad_parameters=dict(min_silence_duration_ms=250)
                )
                text = " ".join(seg.text for seg in segments).strip()
            elapsed = time.time() - t0
            logger.info(f"Transcribed in {elapsed:.2f}s: '{text}'")

            if text:
                if self.auto_spacing and not text.endswith(" "):
                    text = text + " "
                self.type_text(text)
        except Exception as e:
            err_msg = str(e)
            logger.error(f"Error during transcription: {err_msg}")
            if self.device == "cuda" and any(k in err_msg.lower() for k in ["cuda", "cublas", "out of memory", "cudnn"]):
                logger.warning("CUDA error during transcription. Re-initializing Whisper model on CPU (int8) as fallback...")
                try:
                    with self.transcribe_lock:
                        self.device = "cpu"
                        self.compute_type = "int8"
                        from faster_whisper import WhisperModel
                        self.model = WhisperModel(self.model_name, device="cpu", compute_type="int8", cpu_threads=6)
                        logger.info("Successfully re-initialized Whisper model on CPU. Retrying transcription...")
                        t1 = time.time()
                        segments, _ = self.model.transcribe(
                            wav_path,
                            beam_size=1,
                            temperature=0.0,
                            condition_on_previous_text=False,
                            vad_filter=True,
                            vad_parameters=dict(min_silence_duration_ms=250)
                        )
                        text = " ".join(seg.text for seg in segments).strip()
                    elapsed = time.time() - t1
                    logger.info(f"Transcribed (CPU fallback) in {elapsed:.2f}s: '{text}'")
                    if text:
                        if self.auto_spacing and not text.endswith(" "):
                            text = text + " "
                        self.type_text(text)
                except Exception as fallback_err:
                    logger.error(f"Fallback transcription on CPU also failed: {fallback_err}")
        finally:
            if os.path.exists(wav_path):
                try:
                    os.remove(wav_path)
                except OSError:
                    pass

    def type_text(self, text: str):
        if not self.uinput:
            logger.error("Cannot type transcribed text: virtual UInput keyboard is unavailable.")
            return

        logger.info(f"Typing text via keystrokes: '{text}'")
        # Normalize smart punctuation and symbols produced by Whisper
        text = (
            text.replace("“", "\"")
                .replace("”", "\"")
                .replace("‘", "'")
                .replace("’", "'")
                .replace("—", "-")
                .replace("–", "-")
                .replace("…", "...")
        )
        for char in text:
            if char in CHAR_MAP:
                code, shift = CHAR_MAP[char]
                if shift:
                    self.uinput.write(ecodes.EV_KEY, ecodes.KEY_LEFTSHIFT, 1)
                    self.uinput.syn()
                    time.sleep(0.003)
                self.uinput.write(ecodes.EV_KEY, code, 1)
                self.uinput.syn()
                time.sleep(0.012)
                self.uinput.write(ecodes.EV_KEY, code, 0)
                self.uinput.syn()
                if shift:
                    time.sleep(0.003)
                    self.uinput.write(ecodes.EV_KEY, ecodes.KEY_LEFTSHIFT, 0)
                    self.uinput.syn()
                time.sleep(0.006)
            else:
                logger.debug(f"Skipping unmapped character: {repr(char)}")

    def _broadcast_event(self, key_name: str, state: int):
        try:
            sock_path = f"/run/user/{os.getuid()}/chromecast_remote_ui.sock"
            if os.path.exists(sock_path):
                import socket
                with socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as s:
                    s.sendto(f"{key_name}:{state}".encode("utf-8"), sock_path)
        except Exception:
            pass

    def _handle_mic_state_str(self, state: str):
        logger.debug(f"ATVVoice MicStateChanged: {state}")
        test_mode_file = f"/run/user/{os.getuid()}/chromecast_remote_test_mode"
        if state in ("streaming", "opening"):
            self._broadcast_event("KEY_ASSISTANT", 1)
            if not os.path.exists(test_mode_file):
                self.start_recording("atvvoice-chromecast-remote")
            else:
                logger.info("Test mode active: ignored voice recording trigger")
        elif state in ("connected", "idle", "closed"):
            self._broadcast_event("KEY_ASSISTANT", 0)
            if not os.path.exists(test_mode_file):
                self.stop_and_transcribe()

    def _run_dbus_service(self):
        """Runs the D-Bus loop to listen for ATVVoice mic signals and handle external triggers."""
        try:
            import asyncio
            from dbus_fast.aio import MessageBus
            from dbus_fast.service import ServiceInterface, method
            from dbus_fast.constants import BusType

            daemon = self

            class DictationInterface(ServiceInterface):
                def __init__(self):
                    super().__init__("org.local.Dictation")

                @method()
                def Start(self):
                    daemon.start_recording()

                @method()
                def Stop(self):
                    daemon.stop_and_transcribe()

                @method()
                def Toggle(self):
                    if daemon.record_process is not None:
                        daemon.stop_and_transcribe()
                    else:
                        daemon.start_recording()

                @method()
                def GetStatus(self) -> 's':
                    if daemon.model_loading:
                        return "loading_model"
                    if daemon.record_process is not None:
                        return "recording"
                    return "idle"

            async def main_loop():
                from dbus_fast import Message, MessageType, NameFlag

                bus = await MessageBus(bus_type=BusType.SESSION).connect()
                daemon.dbus_bus = bus

                # Export Dictation service
                dictation_iface = DictationInterface()
                bus.export("/org/local/Dictation", dictation_iface)
                await bus.request_name(
                    "org.local.Dictation",
                    NameFlag.ALLOW_REPLACEMENT | NameFlag.REPLACE_EXISTING,
                )
                logger.info("Exported org.local.Dictation on D-Bus session bus.")

                # Subscribe to ALL ATVVoice MicStateChanged signals by interface+member
                # (resilient to atvvoice starting late, reconnecting, or restarting).
                def _on_dbus_msg(msg):
                    if (
                        msg.message_type == MessageType.SIGNAL
                        and msg.interface == "org.atvvoice.Daemon"
                        and msg.member == "MicStateChanged"
                        and msg.body
                    ):
                        daemon._handle_mic_state_str(str(msg.body[0]))
                    return False

                bus.add_message_handler(_on_dbus_msg)
                match_rule = "type='signal',interface='org.atvvoice.Daemon',member='MicStateChanged'"
                await bus.call(
                    Message(
                        destination="org.freedesktop.DBus",
                        path="/org/freedesktop/DBus",
                        interface="org.freedesktop.DBus",
                        member="AddMatch",
                        signature="s",
                        body=[match_rule],
                    )
                )
                logger.info("Subscribed to ATVVoice MicStateChanged signals (wildcard match).")
                await bus.wait_for_disconnect()

            loop = asyncio.new_event_loop()
            asyncio.set_event_loop(loop)
            daemon.dbus_loop = loop
            loop.run_until_complete(main_loop())
        except Exception as e:
            logger.error(f"D-Bus service error: {e}")

if __name__ == "__main__":
    daemon = VoiceDaemon()
    logger.info("Voice Daemon running. Waiting for voice commands...")
    while daemon.is_running:
        time.sleep(1)
