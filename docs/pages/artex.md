---
title: Test your own site for weak spots
short: Artex
about: Artex is a free program whose agents look for security holes in websites and servers. Luma sets it up and runs it.
words: security pentest penetration test scan website vulnerability hack findings report
more: artex
---
> Careful: test only what is yours, or what you have written permission to test. Anything else is against the law in most countries.

## Before you begin

You need about 9 GB of free space. Windows may add its Linux part (WSL) and then needs a restart.

## Run a test

1. Open **Artex** on the left, under More, and press **Set up Artex**.
2. Pick the model. Some models refuse security tests, even of your own things.
3. Under **May be tested**, add the address of your site. A test stays within the addresses you give it.
4. Start a new test and say what to look for.
5. Watch it under **Live**. If it wants to do something risky, it asks you first.

## Read the result

**Findings** has the worst first, each with its proof. **Fix in a chat** hands one to a model that can mend it. After that, **Test again** checks whether the hole is closed. **Report** writes it all up.

## Good to know

- A test can use a lot of your plan. Set a time limit when you start it.
- If the model of a plan refuses, Luma cuts Artex off from it and pauses the tests, because asking again and again can get an account blocked.
- Artex runs in a closed-off Linux that does not see your files.
