//! Comprimir con todas las opciones (formato, nivel, contrasena, partes, diccionario) y extraer
//! archivos con contrasena o divididos en partes.
//!
//! Varias ideas (bloques solidos, hilos segun el diccionario, abrir cada archivo recien al leerlo)
//! vienen de RustyFiles, licencia MIT.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use super::comprimir::{self, recorrer, CANCELAR, HECHO, TOTAL};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Formato {
    Zip,
    SieteZ,
    TarZst,
    TarGz,
    Tar,
    Rar,
}

impl Formato {
    pub fn ext(self) -> &'static str {
        match self {
            Formato::Zip => "zip",
            Formato::SieteZ => "7z",
            Formato::TarZst => "tar.zst",
            Formato::TarGz => "tar.gz",
            Formato::Tar => "tar",
            Formato::Rar => "rar",
        }
    }
    pub fn admite_clave(self) -> bool {
        matches!(self, Formato::Zip | Formato::SieteZ)
    }
    pub fn admite_nivel(self) -> bool {
        self != Formato::Tar
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nivel {
    Ninguno,
    Rapido,
    Normal,
    Maximo,
}

#[derive(Clone, Debug)]
pub struct Opciones {
    pub formato: Formato,
    pub nivel: Nivel,
    pub clave: Option<String>,
    /// Tamano de cada parte en bytes.
    pub partes: Option<u64>,
    /// Solo 7z, en MB. None = el que corresponde al nivel.
    pub diccionario: Option<u32>,
}

/// `Rar.exe` de WinRAR, si esta instalado. El formato RAR es propietario: solo su programa lo crea.
pub fn rar() -> Option<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os).map(|d| PathBuf::from(d).join("WinRAR\\Rar.exe")).find(|p| p.exists())
}

fn cancelado() -> io::Error {
    // No se usa Interrupted: varias funciones de la biblioteca reintentan al verlo.
    io::Error::new(io::ErrorKind::ConnectionAborted, "cancelado")
}
pub fn es_cancelado(e: &io::Error) -> bool {
    CANCELAR.load(Relaxed) || e.kind() == io::ErrorKind::ConnectionAborted
}

/// Un archivo que se abre recien al leerlo y se cierra al terminar. Lleva la cuenta y atiende Cancelar.
struct Fuente {
    ruta: PathBuf,
    f: Option<File>,
    fin: bool,
}
impl Fuente {
    fn nueva(ruta: &Path) -> Fuente {
        Fuente { ruta: ruta.to_path_buf(), f: None, fin: false }
    }
}
impl Read for Fuente {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.fin {
            return Ok(0);
        }
        if CANCELAR.load(Relaxed) {
            return Err(cancelado());
        }
        if self.f.is_none() {
            self.f = Some(File::open(&self.ruta).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", self.ruta.display())))?);
        }
        let n = self.f.as_mut().map(|f| f.read(b)).unwrap_or(Ok(0))?;
        if n == 0 {
            self.f = None;
            self.fin = true;
        }
        HECHO.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}

// ---------------------------------------------------------------------------------------------
// Partes
// ---------------------------------------------------------------------------------------------

fn parte(base: &Path, n: usize) -> PathBuf {
    let mut s = base.as_os_str().to_owned();
    s.push(format!(".{n:03}"));
    s.into()
}

/// Escribe en uno o varios archivos como si fuera uno solo.
struct Salida {
    base: PathBuf,
    tope: u64,
    v: Vec<File>,
    pos: u64,
    largo: u64,
}

impl Salida {
    fn nueva(base: &Path, partes: Option<u64>) -> Salida {
        Salida { base: base.to_path_buf(), tope: partes.unwrap_or(u64::MAX).max(1), v: Vec::new(), pos: 0, largo: 0 }
    }
    fn ruta(&self, n: usize) -> PathBuf {
        if self.tope == u64::MAX { self.base.clone() } else { parte(&self.base, n + 1) }
    }
    /// Si al final todo cupo en una parte, queda con el nombre normal. Devuelve el primer archivo.
    fn cerrar(mut self) -> io::Result<PathBuf> {
        for f in &mut self.v {
            f.flush()?;
        }
        let (n, primera) = (self.v.len(), self.ruta(0));
        self.v.clear();
        if self.tope != u64::MAX && n == 1 {
            std::fs::rename(&primera, &self.base)?;
            return Ok(self.base.clone());
        }
        Ok(primera)
    }
}

impl Write for Salida {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if b.is_empty() {
            return Ok(0);
        }
        let i = (self.pos / self.tope) as usize;
        while self.v.len() <= i {
            if self.v.len() >= 999 {
                return Err(io::Error::other(crate::i18n::tr("Salen más de 999 partes: elige un tamaño más grande.")));
            }
            let r = self.ruta(self.v.len());
            self.v.push(File::create(r)?);
        }
        let dentro = self.pos % self.tope;
        let n = (b.len() as u64).min(self.tope - dentro) as usize;
        let f = &mut self.v[i];
        f.seek(SeekFrom::Start(dentro))?;
        let n = f.write(&b[..n])?;
        self.pos += n as u64;
        self.largo = self.largo.max(self.pos);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn mover(p: SeekFrom, pos: u64, largo: u64) -> io::Result<u64> {
    let n = match p {
        SeekFrom::Start(n) => Some(n),
        SeekFrom::Current(d) => pos.checked_add_signed(d),
        SeekFrom::End(d) => largo.checked_add_signed(d),
    };
    n.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "posición"))
}
impl Seek for Salida {
    fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
        self.pos = mover(p, self.pos, self.largo)?;
        Ok(self.pos)
    }
}

/// Lee varias partes como un solo archivo.
pub struct Entrada {
    v: Vec<(File, u64, u64)>,
    largo: u64,
    pos: u64,
}

impl Entrada {
    /// `x.7z.001` trae las demas partes; cualquier otro archivo se abre solo.
    pub fn abrir(p: &Path) -> io::Result<Entrada> {
        let rutas = match base_de_partes(p) {
            Some(b) => (1..1000).map(|n| parte(&b, n)).take_while(|p| p.is_file()).collect(),
            None => vec![p.to_path_buf()],
        };
        let (mut v, mut largo) = (Vec::new(), 0);
        for r in rutas {
            let f = File::open(r)?;
            let n = f.metadata()?.len();
            v.push((f, largo, n));
            largo += n;
        }
        Ok(Entrada { v, largo, pos: 0 })
    }
}
impl Read for Entrada {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let Some((f, ini, n)) = self.v.iter_mut().find(|x| self.pos >= x.1 && self.pos < x.1 + x.2) else { return Ok(0) };
        let dentro = self.pos - *ini;
        f.seek(SeekFrom::Start(dentro))?;
        let k = (b.len() as u64).min(*n - dentro) as usize;
        let k = f.read(&mut b[..k])?;
        self.pos += k as u64;
        Ok(k)
    }
}
impl Seek for Entrada {
    fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
        self.pos = mover(p, self.pos, self.largo)?;
        Ok(self.pos)
    }
}

/// «x.7z.001» -> «x.7z».
pub fn base_de_partes(p: &Path) -> Option<PathBuf> {
    let e = p.extension()?.to_string_lossy();
    (e.len() == 3 && e.bytes().all(|b| b.is_ascii_digit())).then(|| p.with_extension(""))
}

// ---------------------------------------------------------------------------------------------
// Crear
// ---------------------------------------------------------------------------------------------

type Elemento = (PathBuf, String, bool, u64);

/// Comprime `rutas`. Devuelve el primer archivo creado y cuantos archivos entraron.
pub fn crear(destino: &Path, rutas: &[PathBuf], o: &Opciones) -> io::Result<(PathBuf, usize)> {
    CANCELAR.store(false, Relaxed);
    HECHO.store(0, Relaxed);
    let lista = recorrer(rutas);
    TOTAL.store(lista.iter().map(|x| x.3).sum::<u64>().max(1), Relaxed);
    let n = lista.iter().filter(|x| !x.2).count();
    if o.formato == Formato::Rar {
        return crear_rar(destino, rutas, o).map(|p| (p, n));
    }
    let clave = o.clave.as_deref().filter(|c| !c.is_empty() && o.formato.admite_clave());
    let mut s = Salida::nueva(destino, o.partes);
    let r = match o.formato {
        Formato::Zip => zip(&lista, &mut s, o.nivel, clave),
        Formato::SieteZ => siete(&lista, &mut s, o.nivel, clave, o.diccionario),
        _ => tar_(&lista, &mut s, o),
    };
    match r {
        Ok(()) => s.cerrar().map(|p| (p, n)),
        Err(e) => {
            // No se deja nada a medias.
            let k = s.v.len();
            let rutas: Vec<PathBuf> = (0..k).map(|i| s.ruta(i)).collect();
            drop(s);
            rutas.iter().for_each(|r| {
                let _ = std::fs::remove_file(r);
            });
            Err(if es_cancelado(&e) { cancelado() } else { e })
        }
    }
}

fn zip(lista: &[Elemento], s: &mut Salida, nivel: Nivel, clave: Option<&str>) -> io::Result<()> {
    use zip::{write::SimpleFileOptions, AesMode, CompressionMethod as M, ZipWriter};
    let mut z = ZipWriter::new(BufWriter::with_capacity(1 << 20, s));
    for (ruta, nombre, es_dir, tam) in lista {
        let mut op = SimpleFileOptions::default().large_file(*tam > u32::MAX as u64 - 1024);
        op = match nivel {
            Nivel::Ninguno => op.compression_method(M::Stored),
            // Lo que ya viene comprimido no se achica mas: se guarda directo.
            _ if comprimir::ya_comprimido(ruta) => op.compression_method(M::Stored),
            n => op.compression_method(M::Deflated).compression_level(Some(match n {
                Nivel::Rapido => 1,
                Nivel::Normal => 6,
                _ => 9,
            })),
        };
        if let Some(t) = comprimir::fecha_zip(ruta) {
            op = op.last_modified_time(t);
        }
        if *es_dir {
            z.add_directory(nombre.trim_end_matches('/'), op).map_err(io::Error::other)?;
            continue;
        }
        if let Some(c) = clave {
            op = op.with_aes_encryption(AesMode::Aes256, c);
        }
        z.start_file(nombre.as_str(), op).map_err(io::Error::other)?;
        io::copy(&mut BufReader::with_capacity(256 * 1024, Fuente::nueva(ruta)), &mut z)?;
    }
    z.finish().map_err(io::Error::other)?.flush()
}

fn de7z(e: sevenz_rust2::Error) -> io::Error {
    match e {
        sevenz_rust2::Error::Io(e, _) => e,
        e => io::Error::other(e.to_string()),
    }
}

fn siete(lista: &[Elemento], s: &mut Salida, nivel: Nivel, clave: Option<&str>, dic_mb: Option<u32>) -> io::Result<()> {
    use sevenz_rust2::{encoder_options::*, ArchiveEntry, ArchiveWriter, EncoderConfiguration, EncoderMethod, Password, SourceReader};
    const BLOQUE: u64 = 1 << 30;
    let mut z = ArchiveWriter::new(BufWriter::with_capacity(1 << 20, s)).map_err(de7z)?;
    let metodo = match nivel {
        Nivel::Ninguno => EncoderConfiguration::new(EncoderMethod::COPY),
        n => {
            let (l, propio) = match n {
                Nivel::Rapido => (1, 1u64),
                Nivel::Normal => (5, 16),
                _ => (9, 64),
            };
            // Un diccionario mas grande que los datos solo gasta memoria.
            let total = lista.iter().map(|x| x.3).sum::<u64>();
            let dic = (dic_mb.map(|m| m as u64).unwrap_or(propio) << 20).min(total.next_power_of_two()).clamp(1 << 16, 1 << 30);
            // Cada hilo ocupa unas 11 veces el diccionario: entre todos, cerca de 1 GB.
            let trozo = (dic * 4).max(32 << 20);
            let nucleos = std::thread::available_parallelism().map_or(4, |n| n.get()) as u64;
            let hilos = nucleos.min((1u64 << 30) / (dic * 11 + trozo)).max(1) as u32;
            let mut o = if hilos > 1 { Lzma2Options::from_level_mt(l, hilos, trozo) } else { Lzma2Options::from_level(l) };
            o.set_dictionary_size(dic as u32);
            EncoderConfiguration::new(EncoderMethod::LZMA2).with_options(EncoderOptions::Lzma2(o))
        }
    };
    match clave {
        Some(c) => {
            z.set_content_methods(vec![AesEncoderOptions::new(Password::new(c)).into(), metodo]);
            // Con clave tampoco se ven los nombres de adentro.
            z.set_encrypt_header(true);
        }
        None => {
            z.set_content_methods(vec![metodo]);
        }
    }
    for (ruta, nombre, _, _) in lista.iter().filter(|x| x.2 || x.3 == 0) {
        z.push_archive_entry::<&[u8]>(ArchiveEntry::from_path(ruta, nombre.trim_end_matches('/').to_string()), None).map_err(de7z)?;
    }
    let archivos: Vec<&Elemento> = lista.iter().filter(|x| !x.2 && x.3 > 0).collect();
    let mut i = 0;
    while i < archivos.len() {
        let (mut j, mut b) = (i, 0);
        while j < archivos.len() && (j == i || b + archivos[j].3 <= BLOQUE) {
            b += archivos[j].3;
            j += 1;
        }
        let e = archivos[i..j].iter().map(|x| ArchiveEntry::from_path(&x.0, x.1.clone())).collect();
        let f = archivos[i..j].iter().map(|x| SourceReader::new(Fuente::nueva(&x.0))).collect::<Vec<_>>();
        z.push_archive_entries(e, f).map_err(de7z)?;
        i = j;
    }
    z.finish()?.flush()
}

fn tar_(lista: &[Elemento], s: &mut Salida, o: &Opciones) -> io::Result<()> {
    fn juntar<W: Write>(lista: &[Elemento], w: W) -> io::Result<W> {
        let mut t = tar::Builder::new(w);
        for (ruta, nombre, es_dir, _) in lista {
            let m = std::fs::metadata(ruta)?;
            let mut h = tar::Header::new_gnu();
            h.set_metadata(&m);
            if *es_dir {
                h.set_entry_type(tar::EntryType::Directory);
                h.set_size(0);
                t.append_data(&mut h, nombre, io::empty())?;
            } else {
                h.set_entry_type(tar::EntryType::Regular);
                // Si el archivo crece mientras se lee, no puede pasarse de lo anotado.
                h.set_size(m.len());
                t.append_data(&mut h, nombre, BufReader::with_capacity(256 * 1024, Fuente::nueva(ruta)).take(m.len()))?;
            }
        }
        t.into_inner()
    }
    let w = BufWriter::with_capacity(1 << 20, s);
    match o.formato {
        Formato::TarZst => {
            let n = match o.nivel {
                Nivel::Ninguno | Nivel::Rapido => 1,
                Nivel::Normal => 6,
                Nivel::Maximo => 19,
            };
            let mut e = zstd::Encoder::new(w, n)?;
            e.include_checksum(true)?;
            let _ = e.multithread(std::thread::available_parallelism().map_or(4, |n| n.get()).min(16) as u32);
            juntar(lista, e)?.finish()?.flush()
        }
        Formato::TarGz => {
            let n = match o.nivel {
                Nivel::Ninguno => 0,
                Nivel::Rapido => 1,
                Nivel::Normal => 6,
                Nivel::Maximo => 9,
            };
            juntar(lista, flate2::write::GzEncoder::new(w, flate2::Compression::new(n)))?.finish()?.flush()
        }
        _ => juntar(lista, w)?.flush(),
    }
}

fn crear_rar(destino: &Path, rutas: &[PathBuf], o: &Opciones) -> io::Result<PathBuf> {
    use std::os::windows::process::CommandExt;
    let exe = rar().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, crate::i18n::tr("Para crear RAR hace falta tener WinRAR instalado.")))?;
    TOTAL.store(0, Relaxed);
    let nivel = match o.nivel {
        Nivel::Ninguno => "-m0",
        Nivel::Rapido => "-m1",
        Nivel::Normal => "-m3",
        Nivel::Maximo => "-m5",
    };
    let mut c = std::process::Command::new(exe);
    c.args(["a", "-r", "-ep1", "-idq", "-y", nivel]);
    if let Some(p) = o.partes {
        c.arg(format!("-v{p}b"));
    }
    c.arg("--").arg(destino).args(rutas);
    let mut h = c.creation_flags(0x0800_0000).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn()?;
    loop {
        if let Some(st) = h.try_wait()? {
            if !st.success() {
                return Err(io::Error::other(crate::i18n::fmt("WinRAR terminó con el error {}.", &[&st.code().unwrap_or(-1)])));
            }
            let una = destino.with_extension("part1.rar");
            return Ok(if destino.exists() { destino.to_path_buf() } else { una });
        }
        if CANCELAR.load(Relaxed) {
            let _ = h.kill();
            return Err(cancelado());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

// ---------------------------------------------------------------------------------------------
// Extraer
// ---------------------------------------------------------------------------------------------

/// Lo que pasa al extraer.
#[derive(Debug)]
pub enum Fallo {
    /// Tiene contrasena, o la que se dio no es.
    Clave,
    Otro(io::Error),
}
impl From<io::Error> for Fallo {
    fn from(e: io::Error) -> Self {
        Fallo::Otro(e)
    }
}

/// Terminaciones de los comprimidos a los que se puede entrar.
pub const LISTADAS: &[&str] = &[".zip", ".7z", ".rar", ".tar", ".tgz", ".tzst", ".cab"];

/// Si se sabe mostrar lo que trae, sin extraerlo.
pub fn se_lista(p: &Path) -> bool {
    let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    !clase(p).is_empty() || n.ends_with(".rar") || n.ends_with(".cab")
}

/// Nombre, tamano (None si es carpeta) y fecha.
pub type Listado = (String, Option<u64>, Option<std::time::SystemTime>);

/// Todo lo que trae un comprimido, sin extraerlo.
pub fn listar(p: &Path) -> Result<Vec<Listado>, Fallo> {
    fn de_tar<R: Read>(r: R) -> Result<Vec<Listado>, Fallo> {
        let mut v = Vec::new();
        for e in tar::Archive::new(r).entries()? {
            let e = e?;
            let t = e.header().entry_type();
            if !(t.is_dir() || t.is_file() || t == tar::EntryType::Continuous) {
                continue;
            }
            let fecha = e.header().mtime().ok().map(|t| std::time::UNIX_EPOCH + std::time::Duration::from_secs(t));
            v.push((String::from_utf8_lossy(&e.path_bytes()).to_string(), (!t.is_dir()).then(|| e.size()), fecha));
        }
        Ok(v)
    }
    let c = clase(p);
    if c.is_empty() {
        return listar_con_tar(p);
    }
    let e = BufReader::with_capacity(1 << 16, Entrada::abrir(p)?);
    match c.as_str() {
        "zip" => {
            let mal = |e: zip::result::ZipError| Fallo::Otro(io::Error::other(e));
            let mut z = zip::ZipArchive::new(e).map_err(mal)?;
            Ok((0..z.len())
                .filter_map(|i| {
                    let f = z.by_index_raw(i).ok()?;
                    Some((f.name().to_string(), (!f.is_dir()).then(|| f.size()), f.last_modified().and_then(|t| comprimir::time_a_systemtime(t).ok())))
                })
                .collect())
        }
        "7z" => {
            let a = sevenz_rust2::ArchiveReader::new(e, sevenz_rust2::Password::empty()).map_err(|e| match e {
                sevenz_rust2::Error::PasswordRequired | sevenz_rust2::Error::MaybeBadPassword(_) => Fallo::Clave,
                e => Fallo::Otro(de7z(e)),
            })?;
            Ok(a.archive().files.iter().map(|f| (f.name().to_string(), (!f.is_directory()).then(|| f.size()), f.has_last_modified_date.then(|| f.last_modified_date().into()))).collect())
        }
        "zst" => de_tar(zstd::Decoder::new(e)?),
        "gz" => de_tar(flate2::read::MultiGzDecoder::new(e)),
        _ => de_tar(e),
    }
}

/// El tar de Windows (libarchive) entiende RAR y CAB.
fn tar_de_windows() -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let mut c = std::process::Command::new(sys.join("System32").join("tar.exe"));
    c.creation_flags(0x0800_0000);
    c
}

/// Lo que escribe tar.exe viene en la pagina de codigos de Windows, salvo que ya sea UTF-8.
fn de_consola(b: &[u8]) -> String {
    if let Ok(t) = std::str::from_utf8(b) {
        return t.to_string();
    }
    use windows::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
    unsafe {
        let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, None);
        let mut v = vec![0u16; n.max(0) as usize];
        MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut v));
        String::from_utf16_lossy(&v)
    }
}

fn listar_con_tar(p: &Path) -> Result<Vec<Listado>, Fallo> {
    let s = tar_de_windows().arg("-tvf").arg(p).stdin(std::process::Stdio::null()).output()?;
    let mut v = Vec::new();
    for l in s.stdout.split(|b| *b == b'\n') {
        let l = de_consola(l);
        // «-rw-r--r--  0 0  0   1234 Oct 22 13:05 carpeta/nombre con espacios.txt»
        let (mut resto, mut campos) = (l.trim_end_matches('\r'), Vec::new());
        while campos.len() < 8 {
            resto = resto.trim_start();
            let Some((a, b)) = resto.split_once(' ') else { break };
            campos.push(a);
            resto = b;
        }
        if campos.len() < 8 || resto.is_empty() || !matches!(campos[0].as_bytes()[0], b'-' | b'd') {
            continue;
        }
        v.push((resto.to_string(), (!campos[0].starts_with('d')).then(|| campos[4].parse().unwrap_or(0)), None));
    }
    if v.is_empty() && !s.status.success() {
        let e = de_consola(&s.stderr).to_lowercase();
        return Err(if e.contains("encrypt") || e.contains("passphrase") || e.contains("password") { Fallo::Clave } else { Fallo::Otro(io::Error::other(e)) });
    }
    Ok(v)
}

/// Extrae solo una parte. `nombre` dice con que ruta queda cada cosa (`None` = no se extrae) y
/// `quiero` son los nombres elegidos, sin barra al final.
pub fn extraer_algunos(p: &Path, destino: &Path, quiero: &[String], nombre: &Nombrar) -> Result<(), Fallo> {
    comprimir::olvidar_cancelacion();
    if !clase(p).is_empty() {
        return extraer_con(p, destino, None, nombre);
    }
    // tar.exe no sabe cambiar nombres: se extrae en una carpeta de al lado y se mueve.
    let todo = destino.join(".todo");
    std::fs::create_dir_all(&todo)?;
    let mut c = tar_de_windows();
    c.arg("-xf").arg(p).arg("-C").arg(&todo).stdin(std::process::Stdio::null());
    // Los corchetes y asteriscos serian comodines. Con letras que su pagina de codigos no tiene, no
    // encuentra el nombre: ahi se extrae todo.
    if quiero.iter().all(|q| q.is_ascii()) {
        c.arg("--").args(quiero.iter().map(|q| q.chars().flat_map(|c| if "[]*?\\".contains(c) { vec!['\\', c] } else { vec![c] }).collect::<String>()));
    }
    let s = c.output()?;
    let mut algo = false;
    for q in quiero {
        let de = todo.join(q.replace('/', "\\"));
        if de.exists() {
            std::fs::rename(&de, destino.join(q.rsplit('/').next().unwrap_or(q)))?;
            algo = true;
        }
    }
    let _ = std::fs::remove_dir_all(&todo);
    if algo {
        return Ok(());
    }
    let e = de_consola(&s.stderr).to_lowercase();
    Err(if e.contains("encrypt") || e.contains("passphrase") || e.contains("password") { Fallo::Clave } else { Fallo::Otro(io::Error::other(e)) })
}

/// Con que ruta se guarda algo del comprimido; `None` si no se guarda.
pub type Nombrar<'a> = dyn Fn(&str) -> Option<String> + 'a;

/// Lo que trae un comprimido, sin extraerlo: (nombre, tamano; None si es carpeta). Hasta `max`.
pub fn contenido(p: &Path, max: usize) -> Option<Vec<(String, Option<u64>)>> {
    let e = BufReader::with_capacity(1 << 16, Entrada::abrir(p).ok()?);
    fn de_tar<R: Read>(r: R, max: usize) -> Option<Vec<(String, Option<u64>)>> {
        let mut a = tar::Archive::new(r);
        Some(a.entries().ok()?.take(max).map_while(|e| e.ok()).map(|e| (String::from_utf8_lossy(&e.path_bytes()).to_string(), (!e.header().entry_type().is_dir()).then(|| e.size()))).collect())
    }
    match clase(p).as_str() {
        "zip" => {
            let mut z = zip::ZipArchive::new(e).ok()?;
            Some((0..z.len().min(max)).filter_map(|i| z.by_index_raw(i).ok().map(|f| (f.name().to_string(), (!f.is_dir()).then(|| f.size())))).collect())
        }
        "7z" => {
            let a = sevenz_rust2::ArchiveReader::new(e, sevenz_rust2::Password::empty()).ok()?;
            Some(a.archive().files.iter().take(max).map(|f| (f.name().to_string(), (!f.is_directory()).then(|| f.size()))).collect())
        }
        "zst" => de_tar(zstd::Decoder::new(e).ok()?, max),
        "gz" => de_tar(flate2::read::MultiGzDecoder::new(e), max),
        "tar" => de_tar(e, max),
        _ => None,
    }
}

/// Ruta segura para lo que viene dentro: nada sale de la carpeta de destino.
fn segura(destino: &Path, nombre: &str) -> Option<PathBuf> {
    let mut p = destino.to_path_buf();
    let mut algo = false;
    for x in nombre.split(['/', '\\']) {
        match x {
            "" | "." => {}
            ".." => return None,
            x if x.contains(':') => return None,
            x => {
                p.push(x.trim_end_matches([' ', '.']));
                algo = true;
            }
        }
    }
    algo.then_some(p)
}

fn copiar(r: &mut dyn Read, salida: &Path) -> io::Result<()> {
    if let Some(p) = salida.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut w = BufWriter::with_capacity(256 * 1024, File::create(salida)?);
    let mut b = vec![0u8; 256 * 1024];
    loop {
        if CANCELAR.load(Relaxed) {
            return Err(cancelado());
        }
        let n = r.read(&mut b)?;
        if n == 0 {
            return w.flush();
        }
        w.write_all(&b[..n])?;
        HECHO.fetch_add(n as u64, Relaxed);
    }
}

/// Que clase de archivo es, mirando el nombre sin el numero de parte.
fn clase(p: &Path) -> String {
    let b = base_de_partes(p).unwrap_or_else(|| p.to_path_buf());
    let n = b.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    for (fin, c) in [(".zip", "zip"), (".7z", "7z"), (".tar.zst", "zst"), (".tzst", "zst"), (".tar.gz", "gz"), (".tgz", "gz"), (".tar", "tar")] {
        if n.ends_with(fin) {
            return c.into();
        }
    }
    String::new()
}

/// Los que se extraen aqui; los demas (rar, iso, cab…) los abre el tar de Windows.
pub fn propio(p: &Path) -> bool {
    let c = clase(p);
    matches!(c.as_str(), "zip" | "7z" | "zst") || (!c.is_empty() && base_de_partes(p).is_some())
}

pub fn extraer(p: &Path, destino: &Path, clave: Option<&str>) -> Result<(), Fallo> {
    extraer_con(p, destino, clave, &|n| Some(n.to_string()))
}

fn extraer_con(p: &Path, destino: &Path, clave: Option<&str>, nombre: &Nombrar) -> Result<(), Fallo> {
    let e = BufReader::with_capacity(1 << 20, Entrada::abrir(p)?);
    match clase(p).as_str() {
        "zip" => extraer_zip(e, destino, clave, nombre),
        "7z" => extraer_7z(e, destino, clave, nombre),
        "zst" => extraer_tar(zstd::Decoder::new(e)?, destino, nombre),
        "gz" => extraer_tar(flate2::read::MultiGzDecoder::new(e), destino, nombre),
        _ => extraer_tar(e, destino, nombre),
    }
}

fn extraer_zip<R: Read + Seek>(r: R, destino: &Path, clave: Option<&str>, nombre: &Nombrar) -> Result<(), Fallo> {
    let mal = |e: zip::result::ZipError| Fallo::Otro(io::Error::other(e));
    let mut z = zip::ZipArchive::new(r).map_err(mal)?;
    TOTAL.store((0..z.len()).filter_map(|i| z.by_index_raw(i).ok().map(|f| f.size())).sum::<u64>().max(1), Relaxed);
    for i in 0..z.len() {
        let (cifrado, queda) = {
            let f = z.by_index_raw(i).map_err(mal)?;
            (f.encrypted(), nombre(f.name()))
        };
        let Some(queda) = queda else { continue };
        let mut f = match (cifrado, clave) {
            (true, None) => return Err(Fallo::Clave),
            (true, Some(c)) => z.by_index_decrypt(i, c.as_bytes()).map_err(|e| match e {
                zip::result::ZipError::InvalidPassword => Fallo::Clave,
                e => mal(e),
            })?,
            _ => z.by_index(i).map_err(mal)?,
        };
        let Some(s) = segura(destino, &queda) else { continue };
        if f.is_dir() {
            std::fs::create_dir_all(&s)?;
            continue;
        }
        let fecha = f.last_modified().and_then(|t| comprimir::time_a_systemtime(t).ok());
        copiar(&mut f, &s)?;
        if let (Some(t), Ok(a)) = (fecha, File::options().write(true).open(&s)) {
            let _ = a.set_modified(t);
        }
    }
    Ok(())
}

fn extraer_7z<R: Read + Seek>(r: R, destino: &Path, clave: Option<&str>, nombre: &Nombrar) -> Result<(), Fallo> {
    use sevenz_rust2::{ArchiveReader, Error, Password};
    let con = clave.is_some();
    let mal = move |e: Error| match e {
        Error::PasswordRequired | Error::MaybeBadPassword(_) => Fallo::Clave,
        // Con una clave equivocada lo descifrado es basura y falla de cualquier forma.
        Error::ChecksumVerificationFailed | Error::NextHeaderCrcMismatch if con => Fallo::Clave,
        e => Fallo::Otro(de7z(e)),
    };
    let mut a = ArchiveReader::new(r, clave.map(Password::new).unwrap_or_else(Password::empty)).map_err(mal)?;
    if !con && (0..a.archive().files.len()).any(|i| a.archive().is_file_encrypted(i)) {
        return Err(Fallo::Clave);
    }
    TOTAL.store(a.archive().files.iter().map(|f| f.size()).sum::<u64>().max(1), Relaxed);
    a.for_each_entries(|e, r| {
        let Some(s) = nombre(e.name()).and_then(|n| segura(destino, &n)) else {
            // Lo que no se guarda igual hay que leerlo: en un bloque solido viene seguido.
            io::copy(r, &mut io::sink())?;
            return Ok(true);
        };
        if e.is_directory() {
            std::fs::create_dir_all(&s)?;
        } else {
            copiar(r, &s)?;
            if e.has_last_modified_date {
                if let Ok(a) = File::options().write(true).open(&s) {
                    let _ = a.set_modified(e.last_modified_date().into());
                }
            }
        }
        Ok(true)
    })
    .map_err(mal)
}

fn extraer_tar<R: Read>(r: R, destino: &Path, nombre: &Nombrar) -> Result<(), Fallo> {
    let mut a = tar::Archive::new(r);
    for e in a.entries()? {
        let mut e = e?;
        let Some(n) = nombre(&String::from_utf8_lossy(&e.path_bytes())) else { continue };
        let Some(s) = segura(destino, &n) else { continue };
        match e.header().entry_type() {
            tar::EntryType::Directory => std::fs::create_dir_all(&s)?,
            // Los enlaces no se crean: podrian apuntar fuera de la carpeta.
            tar::EntryType::Regular | tar::EntryType::Continuous => {
                let t = e.header().mtime().ok();
                copiar(&mut e, &s)?;
                if let (Some(t), Ok(a)) = (t, File::options().write(true).open(&s)) {
                    let _ = a.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(t));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn op(formato: Formato) -> Opciones {
        Opciones { formato, nivel: Nivel::Normal, clave: None, partes: None, diccionario: None }
    }

    #[test]
    fn ida_y_vuelta_de_todo() {
        // Estas pruebas comparten los contadores: van todas en una para no pisarse.
        let raiz = std::env::temp_dir().join(format!("vantel-emp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        let d = raiz.join("datos");
        std::fs::create_dir_all(d.join("sub").join("vacía")).unwrap();
        std::fs::write(d.join("a.txt"), "hola ñandú ".repeat(20_000)).unwrap();
        std::fs::write(d.join("cero"), "").unwrap();
        // Azar de verdad, para que ningun formato lo pueda achicar.
        let mut x = 88_172_645_463_325_252u64;
        let ruido: Vec<u8> = (0..700_000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 24) as u8
            })
            .collect();
        std::fs::write(d.join("sub").join("b.bin"), &ruido).unwrap();
        let mut k = 0;
        let mut probar = |o: Opciones| {
            k += 1;
            let z = raiz.join(format!("x{k}.{}", o.formato.ext()));
            let (p, n) = crear(&z, &[d.clone()], &o).unwrap_or_else(|e| panic!("{o:?}: {e}"));
            assert_eq!(n, 3, "{o:?}");
            let fuera = raiz.join(format!("s{k}"));
            if o.clave.is_some() {
                assert!(matches!(extraer(&p, &fuera, None), Err(Fallo::Clave)), "{o:?} abrió sin clave");
                assert!(matches!(extraer(&p, &fuera, Some("mala")), Err(Fallo::Clave)), "{o:?} abrió con otra clave");
            }
            if o.clave.is_none() {
                let c = contenido(&p, 100).unwrap_or_else(|| panic!("{o:?}: sin lista"));
                assert!(c.iter().any(|x| x.0 == "datos/sub/b.bin" && x.1 == Some(700_000)), "{o:?}: {c:?}");
            }
            extraer(&p, &fuera, o.clave.as_deref()).unwrap_or_else(|e| panic!("{o:?}: {e:?}"));
            assert_eq!(std::fs::read_to_string(fuera.join("datos/a.txt")).unwrap(), "hola ñandú ".repeat(20_000), "{o:?}");
            assert!(std::fs::read(fuera.join("datos/sub/b.bin")).unwrap() == ruido, "{o:?}");
            assert_eq!(std::fs::metadata(fuera.join("datos/cero")).unwrap().len(), 0, "{o:?}");
            assert!(fuera.join("datos/sub/vacía").is_dir(), "{o:?}");
            p
        };
        for f in [Formato::Zip, Formato::SieteZ, Formato::TarZst, Formato::TarGz, Formato::Tar] {
            for nivel in [Nivel::Ninguno, Nivel::Rapido, Nivel::Normal, Nivel::Maximo] {
                probar(Opciones { nivel, ..op(f) });
            }
            let p = probar(Opciones { partes: Some(100_000), nivel: Nivel::Ninguno, ..op(f) });
            assert!(p.to_string_lossy().ends_with(".001"), "{f:?}");
            assert_eq!(std::fs::metadata(&p).unwrap().len(), 100_000);
            // Si cabe en una sola, no queda dividido.
            let p = probar(Opciones { partes: Some(1 << 30), ..op(f) });
            assert!(!p.to_string_lossy().ends_with(".001"));
            if f.admite_clave() {
                probar(Opciones { clave: Some("ñ clave 1".into()), ..op(f) });
                probar(Opciones { clave: Some("x".into()), partes: Some(300_000), ..op(f) });
            }
        }
        probar(Opciones { diccionario: Some(1), ..op(Formato::SieteZ) });
        probar(Opciones { diccionario: Some(256), ..op(Formato::SieteZ) });
        // Los nombres tampoco se ven en un 7z con clave.
        let (p, _) = crear(&raiz.join("n.7z"), &[d.clone()], &Opciones { clave: Some("x".into()), ..op(Formato::SieteZ) }).unwrap();
        let b = std::fs::read(p).unwrap();
        let w: Vec<u8> = "a.txt".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        assert!(!b.windows(w.len()).any(|x| x == w));
        // El 7z y el ZIP los entiende tambien el tar de Windows.
        for f in [Formato::SieteZ, Formato::Zip, Formato::TarZst] {
            let (p, _) = crear(&raiz.join(format!("w.{}", f.ext())), &[d.clone()], &op(f)).unwrap();
            let s = std::process::Command::new("C:\\Windows\\System32\\tar.exe").arg("-tf").arg(&p).output().unwrap();
            assert!(s.status.success() && String::from_utf8_lossy(&s.stdout).contains("sub/b.bin"), "{f:?}: {}", String::from_utf8_lossy(&s.stderr));
        }
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn nada_sale_de_la_carpeta() {
        let d = Path::new("C:\\destino");
        assert!(segura(d, "../../x").is_none() && segura(d, "a/../../x").is_none() && segura(d, "C:/x").is_none() && segura(d, "a.txt:oculto").is_none());
        assert_eq!(segura(d, "/a//b.txt").unwrap(), d.join("a").join("b.txt"));
        assert_eq!(base_de_partes(Path::new("a/x.7z.001")).unwrap(), Path::new("a/x.7z"));
        assert!(base_de_partes(Path::new("a/x.7z")).is_none());
    }
}
