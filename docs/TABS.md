# Build your own tab

![Making a new tab](img/new-tab.png)

## The easy way

1. Press **+** in the tab list.
2. Name it and pick a starting point:
   - **Blank**: nothing in it, Claude builds what you describe
   - **Planner**: tasks with due dates, time blocks for the day, and a habit grid
   - **Study**: topics by confidence, a log of what you got wrong, exam countdowns
   - **Board**: cards in columns, with a checklist and a date
   - **Tracker**: a table with stages and deadlines, for applications or clients
3. Write what it should do, or leave that empty to use the starting point as it is.
4. **Make it.** With a description, a chat opens where Claude builds it. The tab reloads by itself every time Claude saves.

Later, press **Change it** at the top of the tab and say what should be different. If the tab breaks, it says so and offers **Fix it with Claude**.

Descriptions that work say what you see and what you can do: "a table of my plants with the last watering date; tapping one marks it watered today; the ones that are late are on top".

## Permissions

A tab starts with nothing: no web requests, no files, no Claude. If it needs more, it lists it and you press **Allow** or **Not now**. If the list ever changes, you are asked again. **Access** at the top of the tab shows what it has and takes it away. You can only do that on the computer, not from a phone.

Folders have to be inside your home folder, and private ones (settings, logins, HQ's own) are always refused.

One limit to know: the browser engine has a peer-to-peer feature (WebRTC) that a tab written to be hostile could use to send out what it can read, even without a website on its list. HQ switches it off for normal tab code, but that is not a wall. Do not give a folder to a tab from somebody you do not trust.

## Order, hide, rename, remove

**System, Edit tabs.** Removing a tab moves its folder to `MyHQ/tabs/.trash`, so nothing is lost.

## Share a tab

A tab is one folder in `MyHQ/tabs`. Send that folder. The other person unpacks it and adds it under **System, Edit tabs, Add a tab from a folder**. What you typed into the tab is in its `data` folder: delete that from the copy you send unless you mean to share it. Permissions never travel along, so your friend is asked again.

## Write it by hand

It is plain HTML, CSS and JavaScript. HQ adds a small `hq` object and a stylesheet that follows the theme. The full reference is the guide Claude itself reads: [templates/TABS-GUIDE.md](../templates/TABS-GUIDE.md).
