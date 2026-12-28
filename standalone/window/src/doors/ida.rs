//! The two plugins for IDA, small scripts of Python that go into the person's own folder for plugins on a click. One asks
//! Luma and shows places, and changes nothing. The other writes what the person ticked, and nobody has it who does not want that.

use crate::{hub, keep};
use serde_json::json;
use std::io;
use std::path::{Path, PathBuf};

pub struct Plugin {
    file: &'static str,
    /// Its first line, by which Luma knows its own file.
    mark: &'static str,
    script: &'static str,
}

const ASK: Plugin = Plugin { file: "luma_ask.py", mark: "# Ask Luma, a plugin for IDA", script: include_str!("ida_luma.py") };
pub const HAND: Plugin = Plugin { file: "luma_hand.py", mark: "# Luma's hand, a plugin for IDA", script: include_str!("../hand/ida_hand.py") };

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum There {
    /// IDA has no folder for this person.
    Nowhere,
    No,
    /// One from an older Luma, or for one elsewhere.
    Old,
    Yes,
}

/// The person's folder of IDA. Tests have one of their own, whatever is on this PC.
fn folder() -> Option<PathBuf> {
    if cfg!(any(test, feature = "driver")) {
        return Some(hub::home().join("ida"));
    }
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    set("IDAUSR").and_then(|all| std::env::split_paths(&all).next()).or_else(|| Some(PathBuf::from(set("APPDATA")?).join("Hex-Rays\\IDA Pro")))
}

impl Plugin {
    fn path(&self) -> Option<PathBuf> {
        folder().filter(|f| f.is_dir()).map(|f| f.join("plugins").join(self.file))
    }

    /// The script, which has to know where this Luma and its folder are. Python reads a text of JSON as one of its own.
    fn text(&self) -> io::Result<String> {
        let place = |path: PathBuf| json!(path.display().to_string()).to_string();
        Ok(self.script.replace("\r\n", "\n").replace("LUMA = \"\"", &format!("LUMA = {}", place(std::env::current_exe()?))).replace("HOME = \"\"", &format!("HOME = {}", place(hub::home()))))
    }

    pub fn there(&self) -> There {
        let Some(file) = self.path() else { return There::Nowhere };
        match std::fs::read_to_string(file) {
            Ok(text) if self.text().is_ok_and(|own| own == text) => There::Yes,
            Ok(_) => There::Old,
            Err(_) => There::No,
        }
    }

    /// Puts it there, or takes it away. A file of somebody else by that name stays as it is.
    pub fn put(&self, on: bool) -> Result<(), String> {
        self.put_at(&self.path().ok_or("IDA's folder is not there. Start IDA once, then try again.")?, on)
    }

    fn put_at(&self, file: &Path, on: bool) -> Result<(), String> {
        // One that is empty or full of zeros is what a full disk or a power cut left. It is nobody's.
        if std::fs::read(file).is_ok_and(|text| !text.starts_with(self.mark.as_bytes()) && text.iter().any(|b| *b != 0)) {
            return Err(format!("{} is not Luma's, so it stays as it is.", file.display()));
        }
        let done = if on {
            file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| keep::write(file, self.text()?.as_bytes()))
        } else {
            std::fs::remove_file(file)
        };
        done.map_err(|e| format!("{} cannot be changed: {e}", file.display()))
    }
}

pub fn there() -> There {
    ASK.there()
}

pub fn put(on: bool) -> Result<(), String> {
    ASK.put(on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// All that the plugin asks of IDA. Each of these only reads, shows something of its own, or moves the cursor.
    const READS: [&str; 37] = [
        "ida_funcs.get_func",
        "ida_funcs.get_func_name",
        "ida_hexrays.get_widget_vdui",
        "ida_hexrays.init_hexrays_plugin",
        "ida_ida.inf_get_max_ea",
        "ida_ida.inf_get_min_ea",
        "ida_idaapi.BADADDR",
        "ida_idaapi.PLUGIN_HIDE",
        "ida_idaapi.PLUGIN_KEEP",
        "ida_idaapi.plugin_t",
        "ida_kernwin.AST_DISABLE_FOR_WIDGET",
        "ida_kernwin.AST_ENABLE_FOR_WIDGET",
        "ida_kernwin.BWN_DISASM",
        "ida_kernwin.BWN_PSEUDOCODE",
        "ida_kernwin.MFF_FAST",
        "ida_kernwin.UI_Hooks",
        "ida_kernwin.action_desc_t",
        "ida_kernwin.action_handler_t",
        "ida_kernwin.attach_action_to_popup",
        "ida_kernwin.execute_sync",
        "ida_kernwin.get_screen_ea",
        "ida_kernwin.get_widget_type",
        "ida_kernwin.is_idaq",
        "ida_kernwin.jumpto",
        "ida_kernwin.register_action",
        "ida_kernwin.register_timer",
        "ida_kernwin.unregister_action",
        "ida_kernwin.unregister_timer",
        "ida_kernwin.warning",
        "ida_lines.generate_disasm_line",
        "ida_lines.tag_remove",
        "ida_loader.PATH_TYPE_IDB",
        "ida_loader.get_path",
        "ida_nalt.get_imagebase",
        "ida_nalt.get_root_filename",
        "ida_nalt.retrieve_input_file_sha256",
        "idautils.FuncItems",
    ];

    /// All that the other one asks of IDA. Only eight of these change something in the database: two set a comment, one a
    /// name, two a declaration, two a byte, and one marks a point that IDA's own Undo goes back to.
    const HANDS: [&str; 56] = [
        "ida_auto.auto_is_ok",
        "ida_auto.is_auto_enabled",
        "ida_bytes.get_byte",
        "ida_bytes.get_bytes",
        "ida_bytes.get_cmt",
        "ida_bytes.get_flags",
        "ida_bytes.get_original_byte",
        "ida_bytes.has_auto_name",
        "ida_bytes.has_user_name",
        "ida_bytes.is_mapped",
        "ida_bytes.patch_byte",
        "ida_bytes.revert_byte",
        "ida_bytes.set_cmt",
        "ida_funcs.get_func",
        "ida_funcs.get_func_cmt",
        "ida_funcs.set_func_cmt",
        "ida_ida.inf_get_max_ea",
        "ida_ida.inf_get_min_ea",
        "ida_idaapi.BADADDR",
        "ida_idaapi.PLUGIN_HIDE",
        "ida_idaapi.PLUGIN_KEEP",
        "ida_idaapi.PLUGIN_SKIP",
        "ida_idaapi.plugin_t",
        "ida_idp.IDB_Hooks",
        "ida_kernwin.MFF_WRITE",
        "ida_kernwin.UI_Hooks",
        "ida_kernwin.execute_sync",
        "ida_kernwin.is_idaq",
        "ida_kernwin.refresh_idaview_anyway",
        "ida_kernwin.register_timer",
        "ida_kernwin.unregister_timer",
        "ida_loader.PATH_TYPE_IDB",
        "ida_loader.get_path",
        "ida_nalt.del_tinfo",
        "ida_nalt.get_imagebase",
        "ida_nalt.get_root_filename",
        "ida_nalt.get_tinfo",
        "ida_nalt.retrieve_input_file_sha256",
        "ida_name.SN_AUTO",
        "ida_name.SN_CHECK",
        "ida_name.SN_NON_AUTO",
        "ida_name.SN_NOWARN",
        "ida_name.get_name",
        "ida_name.get_name_ea",
        "ida_name.is_uname",
        "ida_name.set_name",
        "ida_range.RANGE_KIND_FUNC",
        "ida_typeinf.PRTYPE_1LINE",
        "ida_typeinf.PT_SIL",
        "ida_typeinf.TINFO_DEFINITE",
        "ida_typeinf.apply_tinfo",
        "ida_typeinf.get_idati",
        "ida_typeinf.parse_decl",
        "ida_typeinf.print_tinfo",
        "ida_typeinf.tinfo_t",
        "ida_undo.create_undo_point",
    ];

    /// What a script has in it besides its comments, and which names of IDA are in that.
    fn asks(script: &str) -> (String, BTreeSet<String>) {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let code: String = script.lines().filter(|l| !l.trim_start().starts_with('#')).map(|l| format!("{l}\n")).collect();
        let mut used = BTreeSet::new();
        for (at, _) in code.match_indices("ida") {
            // The middle of another word.
            if code[..at].ends_with(word) {
                continue;
            }
            let module: String = code[at..].chars().take_while(|c| word(*c)).collect();
            if let Some(rest) = code[at + module.len()..].strip_prefix('.') {
                used.insert(format!("{module}.{}", rest.chars().take_while(|c| word(*c)).collect::<String>()));
            }
        }
        (code, used)
    }

    fn only(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_plugin_reads_and_goes_where_it_is_told() {
        let (code, used) = asks(ASK.script);
        assert_eq!(used, only(&READS));
        // Its own two files: where the cursor stands, and where to go.
        assert_eq!(code.matches("open(").count(), 2);
        // No other way to IDA, and none to the network or a hidden call.
        for word in ["idc", "from ida", "getattr", "eval", "exec(", "socket", "urllib", "shell=True", "__import__", "importlib"] {
            assert!(!code.contains(word), "{word}");
        }
    }

    #[test]
    fn the_hand_only_does_what_it_says() {
        let (code, used) = asks(HAND.script);
        assert_eq!(used, only(&HANDS));
        // Its own three files: what is open, what to do, and what came of it. It takes the second away before it does anything.
        assert_eq!(code.matches("open(").count(), 3);
        // Only when IDA rests and shows no question.
        assert_eq!((code.matches("execute_sync").count(), code.matches("MFF_WRITE").count()), (1, 1));
        for word in ["idc", "from ida", "getattr", "eval", "exec(", "subprocess", "socket", "urllib", "__import__", "importlib", "save_database", "rebase", "del_func", "SN_FORCE"] {
            assert!(!code.contains(word), "{word}");
        }
    }

    /// IDA refuses the second plugin whose class has the same name. IDA's own `ida_feeds` has the class `Plugin`.
    #[test]
    fn no_other_plugin_has_the_same_class() {
        for (plugin, class) in [(ASK, "class AskLumaPlugin(ida_idaapi.plugin_t):"), (HAND, "class LumaHandPlugin(ida_idaapi.plugin_t):")] {
            assert_eq!((plugin.script.matches("plugin_t)").count(), plugin.script.matches(class).count()), (1, 1));
        }
    }

    #[test]
    fn a_file_of_somebody_else_stays() {
        let folder = std::env::temp_dir().join(format!("luma-ida-{}", uuid::Uuid::new_v4().simple()));
        let file = folder.join("plugins\\luma_ask.py");
        // The folder for plugins is made if there is none.
        ASK.put_at(&file, true).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), ASK.text().unwrap());
        // The other one of Luma's is not this one either.
        assert!(HAND.put_at(&file, true).is_err());
        ASK.put_at(&file, false).unwrap();
        assert!(!file.exists());
        // This one is no UTF-8 either.
        for own in [&b"print('mine')"[..], b"# caf\xe9"] {
            std::fs::write(&file, own).unwrap();
            assert!(ASK.put_at(&file, true).is_err() && ASK.put_at(&file, false).is_err());
            assert_eq!(std::fs::read(&file).unwrap(), own);
        }
        // What a full disk or a power cut left of Luma's own can be repaired, and taken away.
        for broken in [&b""[..], &[0; 40]] {
            std::fs::write(&file, broken).unwrap();
            ASK.put_at(&file, true).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), ASK.text().unwrap());
            std::fs::write(&file, broken).unwrap();
            ASK.put_at(&file, false).unwrap();
            assert!(!file.exists());
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn they_know_where_luma_is() {
        let own = json!(std::env::current_exe().unwrap().display().to_string()).to_string();
        for plugin in [ASK, HAND] {
            assert!(plugin.script.starts_with(plugin.mark));
            let text = plugin.text().unwrap();
            assert!(text.contains("\nHOME = \"") && !text.contains("HOME = \"\"") && !text.contains('\r'));
        }
        assert!(ASK.text().unwrap().contains(&format!("\nLUMA = {own}\n")));
    }
}
