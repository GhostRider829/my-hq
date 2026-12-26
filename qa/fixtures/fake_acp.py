"""A pretend ACP agent for qa/channels_qa.py. What it does depends on the message."""
import json
import pathlib
import sys
import threading

sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8")
out, lock, waiting, cancel = sys.stdout, threading.Lock(), {}, threading.Event()
ids = iter(range(0, 10_000))  # starts at 0 on purpose: a real agent does that


def snd(o):
    with lock:
        out.write(json.dumps({"jsonrpc": "2.0", **o}) + "\n")
        out.flush()


def update(sid, u):
    snd({"method": "session/update", "params": {"sessionId": sid, "update": u}})


def say(sid, t):
    for i in range(0, len(t), 40):
        update(sid, {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": t[i:i + 40]}})


def ask(sid, n, cmd, always):
    opts = [{"optionId": "y", "name": "Yes", "kind": "allow_once"}, {"optionId": "n", "name": "No", "kind": "reject_once"}]
    if always:
        opts.insert(1, {"optionId": "a", "name": "Always", "kind": "allow_always"})
    call = {"toolCallId": f"t{n}", "title": "Run a command", "kind": "execute", "status": "pending", "rawInput": {"command": cmd}}
    update(sid, {"sessionUpdate": "tool_call", **call})
    i = next(ids)
    ev = waiting[i] = [threading.Event(), None]
    snd({"id": i, "method": "session/request_permission", "params": {"sessionId": sid, "toolCall": call, "options": opts}})
    ev[0].wait()
    got = (ev[1] or {}).get("outcome", {})
    pick = got.get("optionId") if got.get("outcome") == "selected" else None
    update(sid, {"sessionUpdate": "tool_call_update", "toolCallId": f"t{n}", "status": "completed" if pick in ("y", "a") else "failed",
                 "content": [{"type": "content", "content": {"type": "text", "text": f"picked {pick}"}}]})
    return pick


def turn(mid, p):
    sid, text = p["sessionId"], "".join(b.get("text", "") for b in p["prompt"])
    first = text.split("\n")[0]
    cancel.clear()
    if "die" in first:
        sys.stderr.write("the pretend agent fell over\n")
        sys.stderr.flush()
        import os
        os._exit(3)
    if "write" in first:
        k = ask(sid, 1, "echo hi > made.txt", False)
        if k == "y":
            pathlib.Path("made.txt").write_text("hi\n")
        say(sid, "Made it." if k == "y" else "Left it alone.")
    elif "twice" in first:
        a = ask(sid, 2, "npm test", True)
        say(sid, f"First pick was {a}.")
    elif "slow" in first:
        say(sid, "Starting the long job.")
        cancel.wait(60)
        snd({"id": mid, "result": {"stopReason": "cancelled"}})
        return
    elif "context" in first:
        say(sid, "```\n" + text + "\n```")
    else:
        say(sid, "**Hello** from the pretend agent.")
    snd({"id": mid, "result": {"stopReason": "cancelled" if cancel.is_set() else "end_turn"}})


for line in sys.stdin:
    m = json.loads(line)
    k = m.get("method")
    if k is None:
        ev = waiting.get(m["id"])
        if ev:
            ev[1] = m.get("result")
            ev[0].set()
    elif k == "initialize":
        snd({"id": m["id"], "result": {"protocolVersion": 1, "agentCapabilities": {}, "authMethods": []}})
    elif k == "session/new":
        if "--signin" in sys.argv:
            snd({"id": m["id"], "error": {"code": -32000, "message": "Authentication required"}})
        else:
            snd({"id": m["id"], "result": {"sessionId": "fake-1"}})
    elif k == "session/prompt":
        threading.Thread(target=turn, args=(m["id"], m["params"]), daemon=True).start()
    elif k == "session/cancel":
        cancel.set()
    elif "id" in m:
        snd({"id": m["id"], "error": {"code": -32601, "message": "no such method"}})
