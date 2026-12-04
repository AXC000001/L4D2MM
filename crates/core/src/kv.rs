//! Lector tolerante de archivos KeyValues de Valve (addoninfo.txt, addonlist.txt).
//!
//! Muchos addons traen un `addoninfo.txt` mal formado, así que esto nunca falla:
//! saca todos los pares `clave valor` que encuentre, sin importar el anidamiento.

/// Decodifica bytes a texto: UTF-8 (con o sin BOM) o UTF-16 con BOM.
pub fn decode_text(bytes: &[u8]) -> String {
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn utf16(bytes: &[u8], f: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| f(*c)).collect();
    String::from_utf16_lossy(&units)
}

#[derive(Debug, PartialEq)]
enum Tok {
    Str(String),
    Open,
    Close,
}

fn tokenize(text: &str) -> Vec<Tok> {
    let mut toks = Vec::new();
    let mut it = text.chars().peekable();
    while let Some(&c) = it.peek() {
        match c {
            c if c.is_whitespace() => {
                it.next();
            }
            '{' => {
                it.next();
                toks.push(Tok::Open);
            }
            '}' => {
                it.next();
                toks.push(Tok::Close);
            }
            '/' => {
                it.next();
                if it.peek() == Some(&'/') {
                    for c in it.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                } else {
                    let mut s = String::from("/");
                    take_bare(&mut it, &mut s);
                    toks.push(Tok::Str(s));
                }
            }
            '"' => {
                it.next();
                let mut s = String::new();
                while let Some(c) = it.next() {
                    match c {
                        '"' => break,
                        '\\' if it.peek() == Some(&'"') => s.push(it.next().unwrap()),
                        c => s.push(c),
                    }
                }
                toks.push(Tok::Str(s));
            }
            _ => {
                let mut s = String::new();
                take_bare(&mut it, &mut s);
                toks.push(Tok::Str(s));
            }
        }
    }
    toks
}

fn take_bare(it: &mut std::iter::Peekable<std::str::Chars>, s: &mut String) {
    while let Some(&c) = it.peek() {
        if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
            break;
        }
        s.push(c);
        it.next();
    }
}

/// Todos los pares `clave valor` (valores de texto, no bloques), en orden de aparición.
pub fn pairs(text: &str) -> Vec<(String, String)> {
    let toks = tokenize(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        if let Tok::Str(k) = &toks[i] {
            match toks.get(i + 1) {
                Some(Tok::Str(v)) => {
                    out.push((k.clone(), v.clone()));
                    i += 2;
                    continue;
                }
                _ => {
                    i += 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// Primer valor de `key` (sin distinguir mayúsculas).
pub fn get<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addoninfo_normal() {
        let t = r#""AddonInfo"
{
    addonSteamAppID     550
    addontitle          "AK-47 \"Gold\""   // comentario
    addonversion        1.0
    addonauthor         "Fulano"
    addonContent_Skin   1
}"#;
        let p = pairs(t);
        assert_eq!(get(&p, "AddonTitle"), Some("AK-47 \"Gold\""));
        assert_eq!(get(&p, "addonauthor"), Some("Fulano"));
        assert_eq!(get(&p, "addonversion"), Some("1.0"));
        assert_eq!(get(&p, "addoncontent_skin"), Some("1"));
    }

    #[test]
    fn addoninfo_roto_no_falla() {
        let t = "AddonInfo {\n addontitle \"Sin cerrar\n addonauthor Yo\n";
        let p = pairs(t);
        assert!(get(&p, "addontitle").is_some());
    }

    #[test]
    fn utf16_y_bom() {
        let mut b = vec![0xFF, 0xFE];
        for u in "\"t\" \"hola\"".encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_text(&b), "\"t\" \"hola\"");
        assert_eq!(decode_text(b"\xEF\xBB\xBFabc"), "abc");
    }

    #[test]
    fn addonlist() {
        let t = "\"AddonList\"\n{\n\t\"workshop\\123456789.vpk\"\t\t\"1\"\n\t\"mimod.vpk\"\t\"0\"\n}";
        let p = pairs(t);
        assert_eq!(get(&p, "workshop\\123456789.vpk"), Some("1"));
        assert_eq!(get(&p, "mimod.vpk"), Some("0"));
    }
}
