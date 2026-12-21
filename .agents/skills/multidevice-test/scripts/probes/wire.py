"""The headless local API uses length-prefixed JSON over a Unix socket."""

import hashlib
import json
import os
from pathlib import Path
import socket
import struct
import sys
from typing import Any

SOCKET_LIMIT = 108 if sys.platform.startswith("linux") else 104


def local_socket(state_dir: str | Path) -> Path:
    """Resolve Orbist's local Unix socket path (matching crates/headless/src/local/socket.rs)."""
    directory = Path(state_dir)
    direct = directory / "local.sock"
    if len(os.fsencode(direct)) < SOCKET_LIMIT:
        return direct
    digest = hashlib.sha256(os.fsencode(directory)).digest()[:8].hex()
    return Path("/tmp") / f"orbist-{os.getuid()}" / f"{digest}.sock"


def _recv_exact(sock: socket.socket, size: int) -> bytes:
    buf = bytearray()
    while len(buf) < size:
        chunk = sock.recv(size - len(buf))
        if not chunk:
            raise EOFError("local socket closed while reading frame")
        buf.extend(chunk)
    return bytes(buf)


def wire_call(state_dir: str | Path, request: dict[str, Any], timeout: float = 15.0) -> dict[str, Any]:
    """Send one length-prefixed JSON LocalRequest and return the decoded LocalReply."""
    sock_path = local_socket(state_dir)
    payload = json.dumps(request, separators=(",", ":")).encode("utf-8")
    frame = struct.pack("!I", len(payload)) + payload
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
        sock.settimeout(timeout)
        sock.connect(str(sock_path))
        sock.sendall(frame)
        header = _recv_exact(sock, 4)
        length = struct.unpack("!I", header)[0]
        if length > 16 << 20:
            raise ValueError(f"reply frame too large: {length}")
        body = _recv_exact(sock, length)
    return json.loads(body.decode("utf-8"))
