---
title: Give models more tools
short: MCP servers
about: MCP servers connect models to other programs and services, such as GitHub, a database or a browser.
words: mcp server tools connect github database browser integration catalog custom connector
more: mcp-servers
---
1. Open **MCPs** on the left and press **Catalog**.
2. Pick a server. Fill in a key if it asks for one, and press **Add MCP**.
3. Press **Probe** in its row to see whether it answers.

An open chat has the new tools from its next message on.

![MCP servers, with the Catalog at the top](pictures/mcps.png)

**+ Custom MCP** takes any other server, by its web address or as a program on your PC.

## If it does not work

- **"Needs uv":** run `winget install astral-sh.uv` in PowerShell, then start Luma again.
- **It crashed, or its program was not open yet:** press **Restart servers**.

## Good to know

- Tools ask you before they run. Under **Tools** in the row you can mark those that only look.
- Each server's tools use up some of your plan in every message. Switch off what you do not need.
- Keys you type here are kept as plain text on this PC.
