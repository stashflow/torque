//! Fixtures are synthetic (field names from memory, U-P10-2).
#![allow(clippy::unwrap_used)]

use torque_library::*;

const ACF: &str = r#""AppState"
{
	"appid"		"12345"
	"name"		"Example \"Quoted\" Game"
	"installdir"		"Example Game"
	"UserConfig"
	{
		"language"		"english"
	}
	// comment line
}
"#;

#[test]
fn steam_and_epic_manifests() {
    let g = steam_app(ACF, r"D:\SteamLibrary").unwrap();
    assert_eq!(g.id, "12345");
    assert_eq!(g.name, "Example \"Quoted\" Game");
    assert_eq!(
        g.install_dir,
        r"D:\SteamLibrary\steamapps\common\Example Game"
    );
    let e = epic_item(r#"{"AppName":"Fortnite","DisplayName":"Fortnite","InstallLocation":"C:\\Games\\Fortnite","LaunchExecutable":"FortniteGame/Binaries/Win64/FortniteLauncher.exe"}"#).unwrap();
    assert_eq!(e.launcher, "epic");
    assert!(e.executable.is_some());
    assert!(matches!(
        epic_item(r#"{"DisplayName":"x"}"#),
        Err(ParseError::Missing("AppName"))
    ));
    let lib = library(vec![e.clone(), g.clone(), e]);
    assert_eq!(lib.len(), 2);
}

#[test]
fn malformed_and_hostile_inputs_are_rejected() {
    for bad in [
        "",
        "\"AppState\"",
        "\"AppState\" {",
        "\"AppState\" { \"a\" }",
        "AppState { }",
        "\"AppState\" {} trailing",
    ] {
        assert!(parse_kv(bad).is_err(), "{bad:?}");
    }
    let deep = format!("\"r\" {}{}", "{ \"k\" ".repeat(100), "}".repeat(101));
    assert!(matches!(parse_kv(&deep), Err(ParseError::TooDeep(_))));
    assert!(steam_app("\"Other\" { }", "x").is_err());
    assert!(steam_app("\"AppState\" { \"appid\" \"1\" }", "x").is_err());
}
