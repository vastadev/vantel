//! Colores de sintaxis de Notas, linea por linea (rapido y sin estado entre lineas, salvo los
//! comentarios de bloque, que se marcan solo dentro de la misma linea).
//!
//! Reconoce el lenguaje por la extension. En texto simple igual se distinguen numeros, textos
//! entre comillas, enlaces y encabezados de Markdown, para que no se vea todo de un solo color.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Clase {
    Clave,
    Tipo,
    Texto,
    Numero,
    Comentario,
    Funcion,
    Simbolo,
    Titulo,
    Enlace,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lenguaje {
    Plano,
    Markdown,
    /// Lenguajes con // y /* */ (Rust, C, JS, Java, Go...).
    C(&'static [&'static str]),
    /// Lenguajes con # (Python, shell, TOML, PowerShell...).
    Numeral(&'static [&'static str]),
    Sql,
    Bat,
    Json,
    Html,
    Ini,
}

const RUST: &[&str] = &["as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where", "while", "Some", "None", "Ok", "Err"];
const CJS: &[&str] = &[
    "auto", "break", "case", "catch", "class", "const", "continue", "default", "delete", "do", "else", "enum", "export", "extends", "false", "finally", "for", "from", "function", "if", "import", "in", "instanceof", "interface", "let", "new", "null", "of", "private", "protected", "public", "return", "static", "struct", "switch", "this", "throw", "true", "try", "typedef", "typeof", "undefined", "using", "var", "void", "volatile", "while", "yield", "async", "await", "namespace", "package", "func", "go", "defer", "chan", "map", "range", "type", "nil", "sizeof", "include", "define", "override", "virtual", "readonly", "get", "set",
];
const PY: &[&str] = &["and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif", "else", "except", "False", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True", "try", "while", "with", "yield", "self"];
const SH: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac", "function", "return", "in", "export", "local", "echo", "true", "false", "param", "foreach", "switch", "try", "catch", "finally", "begin", "process", "end", "throw", "exit",
];
const TOML: &[&str] = &["true", "false"];
const SQL: &[&str] = &[
    "select", "from", "where", "and", "or", "not", "insert", "into", "values", "update", "set", "delete", "create", "table", "drop", "alter", "join", "left", "right", "inner", "outer", "on", "group", "by", "order", "having", "limit", "as", "null", "is", "in", "distinct", "union", "primary", "key", "foreign", "references", "index", "view", "case", "when", "then", "else", "end", "count", "sum", "avg", "min", "max", "like", "between", "exists",
];
const BAT: &[&str] = &["echo", "set", "if", "else", "goto", "call", "exit", "for", "in", "do", "not", "exist", "defined", "errorlevel", "setlocal", "endlocal", "rem", "pause", "start", "cd", "del", "copy", "move", "mkdir", "shift"];
const TIPOS: &[&str] = &[
    "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64", "bool", "char", "str", "String", "Vec", "Option", "Result", "Box", "int", "long", "short", "float", "double", "byte", "string", "boolean", "void", "unsigned", "signed", "number", "any", "object", "list", "dict", "tuple",
];

/// Lenguaje por el nombre que trae un bloque de codigo Markdown (```rust, ```python...).
pub fn por_nombre(n: &str) -> Lenguaje {
    let n = n.trim().to_lowercase();
    let ext = match n.as_str() {
        "rust" => "rs",
        "python" | "py3" => "py",
        "javascript" | "node" => "js",
        "typescript" => "ts",
        "c++" => "cpp",
        "c#" | "csharp" => "cs",
        "golang" => "go",
        "shell" | "console" | "terminal" => "sh",
        "powershell" | "pwsh" => "ps1",
        "batch" => "bat",
        "kotlin" => "kt",
        "ruby" => "rb",
        "" => "js",
        o => o,
    };
    match por_extension(ext) {
        // Un nombre que no se conoce igual se colorea como codigo comun (textos, numeros, palabras clave).
        Lenguaje::Plano | Lenguaje::Markdown => por_extension("js"),
        l => l,
    }
}

pub fn por_extension(ext: &str) -> Lenguaje {
    match ext.to_lowercase().as_str() {
        "rs" => Lenguaje::C(RUST),
        "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "java" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "go" | "kt" | "swift" | "dart" | "php" | "scss" | "less" | "css" => Lenguaje::C(CJS),
        "py" | "pyw" => Lenguaje::Numeral(PY),
        "sh" | "bash" | "zsh" | "ps1" | "psm1" | "rb" | "pl" | "r" | "yml" | "yaml" | "dockerfile" | "makefile" | "conf" | "gitignore" | "env" => Lenguaje::Numeral(SH),
        "toml" => Lenguaje::Numeral(TOML),
        "sql" => Lenguaje::Sql,
        "bat" | "cmd" => Lenguaje::Bat,
        "json" | "jsonc" => Lenguaje::Json,
        "html" | "htm" | "xml" | "svg" | "xaml" | "vue" => Lenguaje::Html,
        "ini" | "cfg" | "reg" | "inf" | "properties" => Lenguaje::Ini,
        "md" | "markdown" => Lenguaje::Markdown,
        _ => Lenguaje::Plano,
    }
}

/// Tramos con color de una linea: (desde, hasta, clase), en posiciones de caracteres.
pub fn colorear(linea: &str, lg: Lenguaje) -> Vec<(usize, usize, Clase)> {
    let c: Vec<char> = linea.chars().collect();
    let mut v = Vec::new();
    let n = c.len();
    // Lineas enteras.
    let inicio = c.iter().position(|x| !x.is_whitespace()).unwrap_or(n);
    match lg {
        Lenguaje::Markdown if c.get(inicio) == Some(&'#') => return vec![(inicio, n, Clase::Titulo)],
        Lenguaje::Markdown if c.get(inicio) == Some(&'>') => return vec![(inicio, n, Clase::Comentario)],
        Lenguaje::Ini if matches!(c.get(inicio), Some(';') | Some('#')) => return vec![(inicio, n, Clase::Comentario)],
        Lenguaje::Ini if c.get(inicio) == Some(&'[') => return vec![(inicio, n, Clase::Titulo)],
        Lenguaje::Bat if linea.trim_start().to_lowercase().starts_with("rem ") || linea.trim_start().starts_with("::") => return vec![(inicio, n, Clase::Comentario)],
        Lenguaje::Sql if linea.trim_start().starts_with("--") => return vec![(inicio, n, Clase::Comentario)],
        _ => {}
    }
    if lg == Lenguaje::Ini {
        if let Some(k) = c.iter().position(|x| *x == '=' || *x == ':') {
            v.push((inicio, k, Clase::Clave));
            v.push((k, k + 1, Clase::Simbolo));
            colorear_valor(&c, k + 1, &mut v);
            return v;
        }
    }
    let claves: &[&str] = match lg {
        Lenguaje::C(k) | Lenguaje::Numeral(k) => k,
        Lenguaje::Sql => SQL,
        Lenguaje::Bat => BAT,
        Lenguaje::Json => &["true", "false", "null"],
        _ => &[],
    };
    let codigo = !matches!(lg, Lenguaje::Plano | Lenguaje::Markdown);
    let mut i = 0;
    while i < n {
        let ch = c[i];
        // Comentarios.
        if matches!(lg, Lenguaje::C(_)) && ch == '/' && c.get(i + 1) == Some(&'/') {
            v.push((i, n, Clase::Comentario));
            break;
        }
        if matches!(lg, Lenguaje::C(_)) && ch == '/' && c.get(i + 1) == Some(&'*') {
            let fin = (i + 2..n.saturating_sub(1)).find(|k| c[*k] == '*' && c[*k + 1] == '/').map(|k| k + 2).unwrap_or(n);
            v.push((i, fin, Clase::Comentario));
            i = fin;
            continue;
        }
        if matches!(lg, Lenguaje::Numeral(_)) && ch == '#' {
            v.push((i, n, Clase::Comentario));
            break;
        }
        if lg == Lenguaje::Html && linea[byte(&c, i)..].starts_with("<!--") {
            let resto = &linea[byte(&c, i)..];
            let fin = resto.find("-->").map(|b| i + resto[..b + 3].chars().count()).unwrap_or(n);
            v.push((i, fin, Clase::Comentario));
            i = fin;
            continue;
        }
        // Enlaces.
        if ch == 'h' && (linea[byte(&c, i)..].starts_with("http://") || linea[byte(&c, i)..].starts_with("https://")) {
            let fin = (i..n).find(|k| c[*k].is_whitespace() || matches!(c[*k], '"' | '\'' | ')' | '>' | '<')).unwrap_or(n);
            v.push((i, fin, Clase::Enlace));
            i = fin;
            continue;
        }
        // Textos entre comillas.
        if ch == '"' || (codigo && (ch == '\'' || ch == '`')) || (lg == Lenguaje::Markdown && ch == '`') {
            let mut k = i + 1;
            while k < n && c[k] != ch {
                if c[k] == '\\' {
                    k += 1;
                }
                k += 1;
            }
            let fin = (k + 1).min(n);
            // En JSON, un texto seguido de ':' es una clave.
            let es_clave = lg == Lenguaje::Json && c[fin..].iter().find(|x| !x.is_whitespace()) == Some(&':');
            v.push((i, fin, if es_clave { Clase::Clave } else { Clase::Texto }));
            i = fin;
            continue;
        }
        // Html: etiquetas y atributos.
        if lg == Lenguaje::Html && ch == '<' {
            let mut k = i + 1;
            if c.get(k) == Some(&'/') {
                k += 1;
            }
            let f = (k..n).find(|x| !(c[*x].is_alphanumeric() || matches!(c[*x], '-' | ':' | '!'))).unwrap_or(n);
            v.push((i, k, Clase::Simbolo));
            v.push((k, f, Clase::Clave));
            i = f;
            continue;
        }
        // Numeros.
        if ch.is_ascii_digit() && (i == 0 || !(c[i - 1].is_alphanumeric() || c[i - 1] == '_')) {
            let fin = (i..n).find(|k| !(c[*k].is_ascii_alphanumeric() || matches!(c[*k], '.' | '_'))).unwrap_or(n);
            v.push((i, fin, Clase::Numero));
            i = fin;
            continue;
        }
        // Palabras.
        if ch.is_alphabetic() || ch == '_' || ch == '$' || ch == '@' {
            let fin = (i..n).find(|k| !(c[*k].is_alphanumeric() || c[*k] == '_' || c[*k] == '$' || c[*k] == '@' || c[*k] == '-' && lg == Lenguaje::Html)).unwrap_or(n);
            let palabra: String = c[i..fin].iter().collect();
            if codigo {
                let comparar = if matches!(lg, Lenguaje::Sql | Lenguaje::Bat) { palabra.to_lowercase() } else { palabra.clone() };
                let sig = c[fin..].iter().find(|x| !x.is_whitespace()).copied();
                if claves.contains(&comparar.as_str()) {
                    v.push((i, fin, Clase::Clave));
                } else if TIPOS.contains(&palabra.as_str()) || (matches!(lg, Lenguaje::C(_)) && palabra.chars().next().is_some_and(|x| x.is_uppercase()) && palabra.chars().any(|x| x.is_lowercase())) {
                    v.push((i, fin, Clase::Tipo));
                } else if sig == Some('(') || sig == Some('!') {
                    v.push((i, fin, Clase::Funcion));
                } else if lg == Lenguaje::Html && sig == Some('=') {
                    v.push((i, fin, Clase::Funcion));
                } else if matches!(lg, Lenguaje::Numeral(_)) && palabra.starts_with('$') {
                    v.push((i, fin, Clase::Tipo));
                }
            }
            i = fin;
            continue;
        }
        if codigo && "{}[]()<>=+-*/%&|!?:;,.^~".contains(ch) {
            v.push((i, i + 1, Clase::Simbolo));
        }
        if lg == Lenguaje::Markdown && (ch == '*' || ch == '_') && c.get(i + 1) == Some(&ch) {
            let fin = (i + 2..n.saturating_sub(1)).find(|k| c[*k] == ch && c[*k + 1] == ch).map(|k| k + 2).unwrap_or(i + 2);
            v.push((i, fin, Clase::Clave));
            i = fin;
            continue;
        }
        i += 1;
    }
    v
}

fn colorear_valor(c: &[char], desde: usize, v: &mut Vec<(usize, usize, Clase)>) {
    let s: String = c[desde..].iter().collect();
    let t = s.trim();
    if t.is_empty() {
        return;
    }
    let ini = desde + s.chars().take_while(|x| x.is_whitespace()).count();
    let clase = if t.parse::<f64>().is_ok() { Clase::Numero } else { Clase::Texto };
    v.push((ini, c.len(), clase));
}

/// Byte donde empieza el caracter `i`.
fn byte(c: &[char], i: usize) -> usize {
    c[..i].iter().map(|x| x.len_utf8()).sum()
}

/// Color RGB de cada clase (tema oscuro, tipo editor de codigo).
pub fn rgb(cl: Clase, claro: bool) -> u32 {
    if claro {
        match cl {
            Clase::Clave => 0xAF00DB,
            Clase::Tipo => 0x267F99,
            Clase::Texto => 0xA31515,
            Clase::Numero => 0x098658,
            Clase::Comentario => 0x6A737D,
            Clase::Funcion => 0x795E26,
            Clase::Simbolo => 0x505A64,
            Clase::Titulo => 0x0050B4,
            Clase::Enlace => 0x0969DA,
        }
    } else {
        match cl {
            Clase::Clave => 0xC792EA,
            Clase::Tipo => 0x5FD7C8,
            Clase::Texto => 0xA5E075,
            Clase::Numero => 0xF7A35C,
            Clase::Comentario => 0x6E7681,
            Clase::Funcion => 0x82AAFF,
            Clase::Simbolo => 0x89DDFF,
            Clase::Titulo => 0x7AA2F7,
            Clase::Enlace => 0x58A6FF,
        }
    }
}
