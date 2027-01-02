---
title: When something does not work
short: Problems
about: The usual troubles and what helps. Luma names most of them itself, in a line at the top.
words: error models missing none help fix broken crash trouble troubleshooting missing failed stuck slow not working support bug
more: when-something-stops
---
## Luma does not start

- **"Windows protected your PC":** press **More info**, then **Run anyway**. It appears because Luma is not signed.
- **There is no "Run anyway", or Windows names Smart App Control:** Luma cannot run on this PC as Windows is set now.
- **"Luma's core folder is missing":** you started it inside the zip, or moved `Luma.exe` alone. Copy the whole folder `Luma`, see [Install](install#get-luma).

## A line at the top

- **"Node.js is missing" or "too old":** do the first line of [Get what Luma needs](install#get-what-luma-needs), then press **Start again**.
- **"OMP is not installed":** do the third line there, then press **Refresh catalog** on the page Providers.
- **Luma's core stopped:** it starts again by itself. If not, press **Start again**.

Still there? Quit Luma and start it again.

## There are no models

- Finish the sign-in: the black window waits until you click into it and press a key.
- Press **Refresh catalog** on the page Providers.
- If the model belongs to an API key, look whether the key is on in Settings, API keys.

## An answer fails

- **The plan is used up:** wait, or pick a model of another plan. See [Plans and API keys](plans-and-keys#when-a-plan-is-used-up).
- **Anything else:** press **Try again** under the message. If it fails again, try another model.

## It does not do what I asked

- It only talks and changes nothing: look whether the chat is set to [Read only](access).
- It forgets what you said: the chat may be full. See [When a chat gets long](long-chats).
- It changed the wrong thing: [undo it](changes), then say it more exactly.

## Undo is missing

It needs Git, and a folder with less than 20,000 files and 300 MB. The line under the answer says which it is.

## The phone does not reach the PC

See [Luma on your phone](phone#when-it-does-not-reach-the-pc).

## Ask for help

[Open an issue on GitHub](https://github.com/bsodgod/Luma/issues). Say what you did, what you saw, and which version you have: it stands at the bottom left of the window. Take keys and private things out first.
