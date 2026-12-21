"""Exercise Settings → Devices over the local API on two isolated CI hosts."""

import json
import subprocess
import uuid
from contextlib import ExitStack

IMAGE = "orbist-test-node:latest"
BINARY = "/usr/local/bin/orbist"
# Only the authenticated desktop on the coordinator can request a code.
AUTHORIZE = """
import json, socket, struct, sys
with socket.socket(socket.AF_UNIX) as local:
    local.settimeout(10)
    local.connect('/tmp/desk/local.sock')
    payload = json.dumps({'type': 'authorize_device', 'body': {
        'name': 'builder.local', 'profile': 'worker',
        'address': sys.argv[1], 'fingerprint': sys.argv[2],
    }}).encode()
    local.sendall(struct.pack('>I', len(payload)) + payload)
    stream = local.makefile('rb')
    size, = struct.unpack('>I', stream.read(4))
    response = json.loads(stream.read(size))
    assert response['type'] == 'pairing'
    print(json.dumps(response['body']))
"""


def docker(*args, data=None, check=True):
    return subprocess.run(
        ["docker", *args], input=data, text=True, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, check=check, timeout=45,
    )


def host(stack, network):
    cid = docker("run", "-d", "--network", network, "--entrypoint", "sleep",
                 IMAGE, "infinity").stdout.strip()
    stack.callback(docker, "rm", "-f", cid)
    docker("cp", "target/release/orbist-headless", f"{cid}:{BINARY}")
    return cid


def run():
    with ExitStack() as stack:
        network = f"orbist-pairing-{uuid.uuid4().hex}"
        docker("network", "create", "--internal", network)
        stack.callback(docker, "network", "rm", network)
        desk, worker = host(stack, network), host(stack, network)
        address = docker("inspect", "-f",
                         "{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}",
                         worker).stdout.strip()
        pin = docker("exec", worker, BINARY, "remote-key", "--state", "/tmp/worker").stdout.strip()
        docker("exec", "-d", desk, "bash", "-ec",
               "exec orbist --headless coordinator --node loopback --tailnet local "
               "--name desk --port 0 --state /tmp/desk > /tmp/service.log")
        docker("exec", desk, "timeout", "20", "bash", "-ec",
               "grep -m1 '^listening ' <(tail -n +1 -F /tmp/service.log)")
        offer = json.loads(docker("exec", desk, "python3", "-c", AUTHORIZE, address, pin).stdout)
        command = offer["join_command"].split()
        assert command == ["orbist", "--headless", "worker", "--join", "-"]
        code = offer["join_code"]
        assert code.startswith("L.")
        for state, expected in [("impostor", False), ("worker", True), ("worker", False)]:
            result = docker("exec", "-i", worker, *command, "--once", "--state",
                            f"/tmp/{state}", data=code + "\n", check=False)
            assert (result.returncode == 0) == expected
            assert ("enrolled" in result.stdout) == expected
            assert code not in result.stdout + result.stderr
            if expected:
                assert pin[:12] in result.stderr
        print("Desktop pairing passed with separate filesystems, wrong-key refusal and replay refusal")


if __name__ == "__main__":
    run()
