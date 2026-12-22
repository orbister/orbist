"""Exercise Settings → Devices over the local API on two isolated CI hosts."""

import json
import select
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
    stream = local.makefile('rb')
    def call(request):
        payload = json.dumps(request).encode()
        local.sendall(struct.pack('>I', len(payload)) + payload)
        size, = struct.unpack('>I', stream.read(4))
        return json.loads(stream.read(size))

    devices = call({'type': 'discover_devices'})
    assert devices['type'] == 'discovered_devices', devices
    matches = [item for item in devices['body'] if item['transport'] == 'LAN'
               and item['fingerprint'] == sys.argv[1]]
    if not matches:
        sys.stderr.write(f"Expected LAN peer {sys.argv[1]} not found in: {devices['body']}\\n")
        sys.exit(2)
    target = matches[0]
    response = call({'type': 'authorize_device', 'body': {
        'name': target['name'], 'profile': 'worker',
        'address': target['address'], 'fingerprint': target['fingerprint'],
    }})
    assert response['type'] == 'pairing', response
    print(json.dumps(response['body']))
"""

CHECK_MULTICAST = """
import os, sys
IFF_MULTICAST = 0x1000
found = []
for name in sorted(os.listdir('/sys/class/net')):
    if name == 'lo':
        continue
    try:
        flags = int(open(f'/sys/class/net/{name}/flags').read().strip(), 16)
    except OSError:
        continue
    if flags & IFF_MULTICAST:
        found.append(name)
if not found:
    sys.stderr.write("Container network has no multicast-capable interface; mDNS discovery cannot run\\n")
    sys.exit(3)
print(','.join(found))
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
        for cid in (desk, worker):
            mcast = docker("exec", cid, "python3", "-c", CHECK_MULTICAST, check=False)
            assert mcast.returncode == 0, mcast.stderr.strip() or "missing multicast support"
        pin = docker("exec", worker, BINARY, "remote-key", "--state", "/tmp/worker").stdout.strip()
        grouped = f"{pin[:4]} {pin[4:8]} {pin[8:12]}"
        docker("exec", "-d", desk, "bash", "-ec",
               "exec orbist --headless coordinator --node loopback --tailnet local "
               "--name desk --port 0 --state /tmp/desk > /tmp/service.log")
        docker("exec", desk, "timeout", "20", "bash", "-ec",
               "grep -m1 '^listening ' <(tail -n +1 -F /tmp/service.log)")
        command = ["orbist", "--headless", "worker", "--join", "-"]
        waiting = stack.enter_context(subprocess.Popen(
            ["docker", "exec", "-i", worker, *command, "--once", "--state", "/tmp/worker"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        ))
        stack.callback(waiting.kill)
        assert select.select([waiting.stderr], [], [], 15)[0]
        first_line = waiting.stderr.readline()
        assert grouped in first_line, f"expected grouped fingerprint {grouped!r} in {first_line!r}"
        auth = docker("exec", desk, "python3", "-c", AUTHORIZE, pin, check=False)
        assert auth.returncode == 0, f"discovery/authorize failed: {auth.stderr.strip()}"
        offer = json.loads(auth.stdout)
        assert offer["join_command"].split() == command
        code = offer["join_code"]
        assert code.startswith("L.")

        def refused(state):
            result = docker("exec", "-i", worker, *command, "--once", "--state",
                            f"/tmp/{state}", data=code + "\n", check=False)
            assert result.returncode != 0
            assert "enrolled" not in result.stdout
            assert code not in result.stdout + result.stderr

        refused("impostor")
        output, errors = waiting.communicate(code + "\n", timeout=45)
        assert waiting.returncode == 0 and "enrolled" in output
        assert code not in output + errors
        refused("worker")
        print("Desktop pairing passed with separate filesystems, wrong-key refusal and replay refusal")


if __name__ == "__main__":
    run()
