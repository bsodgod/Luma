<div align="center">

<img src="icons/luma.svg" width="72" height="72" alt="Wisp, the face of Luma" />

# Luma

A Windows app in which you chat with AI models and let several of them work together.

<img src="standalone/docs/window.png" alt="A new chat in Luma" width="100%" />

</div>

## Install

Get the zip from [Releases](https://github.com/bsodgod/Luma/releases), unpack it, and follow `START.txt` in it.

To build it, you need Node.js 24 or newer, [OMP](https://github.com/can1357/oh-my-pi), and Rust with the Visual Studio Build Tools:

```powershell
cd standalone\window
cargo build --release
powershell -ExecutionPolicy Bypass -File .\shortcut.ps1   # puts Luma in the Start menu
```

Keep this folder where it is: the program uses its `core`.

Everything else is in the [guide](standalone/window/README.md).

## Credit

Luma grew out of a project by [Ice Cubes (IceCubesYo)](https://github.com/IceCubesYo). His work is where it started, and parts of it still run in `core`. Thank you!

## License

MIT, see [LICENSE](LICENSE).
