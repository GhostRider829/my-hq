# My HQ on your phone

You get the same HQ: your chats, projects, fitness log, usage and every tab you made. It is served by your own computer over [Tailscale](https://tailscale.com), a free private network between your own devices. Nothing is put on the public internet.

![Pairing a phone](img/phone-pair.png)

## Set it up (about ten minutes, once)

**On the computer**

1. Install Tailscale from <https://tailscale.com/download> and sign in.
2. In My HQ open **System** and find **Phone**. Press **Turn on phone access**.
3. The first time, Tailscale may want one yes from you: press **Open the Tailscale page**, allow HTTPS (Serve), come back and press **Turn on phone access** again.
4. Tick **Open HQ quietly when I sign in** right below, so the phone still works after a restart.

**On the phone**

5. Install the **Tailscale** app, sign in with the *same account*, and switch it on. Say yes to the VPN question.

**Pair them**

6. On the computer press **Add a phone**. A QR code appears. It works once, for 10 minutes.
7. Point the phone's camera at it and open the link. The very first load can take up to a minute while the certificate is made.
8. Press **Connect this phone**.

**Put it on the home screen**

9. iPhone (Safari): Share, then **Add to Home Screen**. Android (Chrome): the three dots, then **Add to Home screen**.
10. Open HQ from the new icon. If the icon asks you to pair again (an iPhone can keep the icon separate from Safari), press **Add a phone** on the computer once more and type the new code.

## What it needs every day

- The computer is on and awake, with My HQ running. Asleep means the phone can't reach it. To keep it available: Windows Settings, System, Power, and set sleep to **Never** while plugged in.
- Tailscale is on, on both devices.

## Good to know

- **A paired phone can do whatever you can do in HQ on the computer**, including letting Claude change files there. Use a screen lock.
- **Lost the phone?** System, Phone, **Forget** next to it. It is out at once. Remove it in Tailscale as well.
- Don't continue a chat on the phone while the same chat is still running on the computer. Let it finish, then switch.
- Turning phone access on and off, pairing and switching accounts only work on the computer.
- Anything you save in a custom tab shows up on the other device by itself.

## When it doesn't work

| You see | Do this |
|---|---|
| The very first load times out | Wait a minute and reload. Tailscale is still making the certificate. |
| The page doesn't load at all | Is Tailscale on, on the phone? Is the computer awake? Is My HQ open? |
| "Phone access is on, but Tailscale is not passing it on" | Press **Repair** in System, Phone. |
| The code is refused | Codes work once and for 10 minutes. Press **New code**. |
| It loads the first time, then never again | The computer went to sleep, or HQ closed. See "every day" above. |
| "Tailscale is installed but not signed in" | Open Tailscale from the taskbar corner and sign in. |
