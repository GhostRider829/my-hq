# Stands in for tailscale.exe in ui_qa.py. Keeps what is "served" in FAKE_TS_STATE.
import json, os, sys
f, a = os.environ["FAKE_TS_STATE"], sys.argv[1:]
st = json.load(open(f)) if os.path.exists(f) else {}
if a[:1] == ["status"]:
    print(json.dumps({"BackendState": "Running", "Self": {"DNSName": "my-pc.tail0000.ts.net.", "Online": True}, "CurrentTailnet": {"MagicDNSEnabled": True}, "CertDomains": ["my-pc.tail0000.ts.net"]}))
elif a[:2] == ["serve", "status"]:
    print(json.dumps({"TCP": {p: {"HTTPS": True} for p in st}, "Web": {"my-pc.tail0000.ts.net:" + p: {"Handlers": {"/": {"Proxy": t}}} for p, t in st.items()}} if st else {}))
elif a[:2] == ["serve", "--bg"]:
    st[a[2].split("=")[1]] = a[3]; json.dump(st, open(f, "w")); print("Available within your tailnet")
elif a[:1] == ["serve"] and a[-1] == "off":
    st.pop(a[1].split("=")[1], None); json.dump(st, open(f, "w"))
else:
    sys.exit("fake tailscale: " + " ".join(a))
