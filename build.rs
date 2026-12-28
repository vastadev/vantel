fn main() {
    // Incrusta el icono y los datos de version en el exe (barra de tareas, Explorador, accesos
    // directos y Propiedades > Detalles). Los antivirus y SignPath revisan estos datos: un exe sin
    // empresa ni producto se ve sospechoso.
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut n: Vec<u32> = ver.split(|c: char| !c.is_ascii_digit()).filter_map(|p| p.parse().ok()).take(3).collect();
    n.resize(3, 0);
    let raiz = std::env::var("CARGO_MANIFEST_DIR").unwrap().replace('\\', "\\\\");
    let rc = format!(
        r#"#include <winver.h>
1 ICON DISCARDABLE "{raiz}\\assets\\logo\\vantel.ico"
2 ICON DISCARDABLE "{raiz}\\assets\\logo\\apps\\ico\\vantel-explorador.ico"
3 ICON DISCARDABLE "{raiz}\\assets\\logo\\apps\\ico\\vantel-notas.ico"
4 ICON DISCARDABLE "{raiz}\\assets\\logo\\apps\\ico\\vantel-pdf.ico"
5 ICON DISCARDABLE "{raiz}\\assets\\logo\\apps\\ico\\vantel-tareas.ico"
6 ICON DISCARDABLE "{raiz}\\assets\\logo\\apps\\ico\\vantel-cleaner.ico"
8 ICON DISCARDABLE "{raiz}\\assets\\logo\\apps\\ico\\vantel-descargas.ico"
9 ICON DISCARDABLE "{raiz}\\assets\\logo\\apps\\ico\\vantel-video.ico"
10 ICON DISCARDABLE "{raiz}\\assets\\logo\\apps\\ico\\vantel-musica.ico"
11 ICON DISCARDABLE "{raiz}\\assets\\logo\\apps\\ico\\vantel-mail.ico"
12 ICON DISCARDABLE "{raiz}\\assets\\logo\\apps\\ico\\vantel-imagenes.ico"
1 24 "{manifiesto}"
1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "capataz.cl"
      VALUE "FileDescription", "Vantel"
      VALUE "FileVersion", "{ver}"
      VALUE "InternalName", "vantel"
      VALUE "LegalCopyright", "Copyright (c) 2026 capataz.cl. GPL-3.0-or-later."
      VALUE "OriginalFilename", "vantel.exe"
      VALUE "ProductName", "Vantel"
      VALUE "ProductVersion", "{ver}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        manifiesto = format!("{raiz}\\\\installer\\\\vantel.manifest"),
        a = n[0],
        b = n[1],
        c = n[2]
    );
    let ruta = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("vantel.rc");
    std::fs::write(&ruta, rc).unwrap();
    println!("cargo:rerun-if-changed=assets/logo/vantel.ico");
    println!("cargo:rerun-if-changed=assets/logo/apps/ico");
    println!("cargo:rerun-if-changed=installer/vantel.manifest");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // /RELEASE escribe la suma de comprobacion del PE; /Brepro quita la hora de compilacion, para que
        // el mismo codigo de siempre el mismo archivo.
        println!("cargo:rustc-link-arg-bins=/RELEASE");
        println!("cargo:rustc-link-arg-bins=/Brepro");
    }
    embed_resource::compile(&ruta, embed_resource::NONE);
    copiar_pdfium();
}

/// Deja el motor de Vantel PDF (vendor\pdfium\pdfium.dll) junto al exe compilado (target\debug o
/// target\release), como lo deja el instalador: sin el, PDF no abre y Archivos no muestra miniaturas.
fn copiar_pdfium() {
    println!("cargo:rerun-if-changed=vendor/pdfium/pdfium.dll");
    let origen = std::path::Path::new("vendor/pdfium/pdfium.dll");
    if !origen.exists() {
        println!("cargo:warning=Falta vendor/pdfium/pdfium.dll: Vantel PDF no podra abrir documentos.");
        return;
    }
    // OUT_DIR esta en target\<perfil>\build\…, y cuantas carpetas mas adentro depende de la version de
    // cargo: la del exe es la que contiene a «build».
    let out = std::env::var("OUT_DIR").unwrap();
    let Some(destino) = std::path::Path::new(&out).ancestors().find(|d| d.file_name().is_some_and(|n| n == "build")).and_then(|d| d.parent()).map(|d| d.join("pdfium.dll")) else { return };
    let igual = std::fs::metadata(&destino).ok().zip(std::fs::metadata(origen).ok()).is_some_and(|(a, b)| a.len() == b.len() && a.modified().ok() >= b.modified().ok());
    if !igual {
        if let Err(e) = std::fs::copy(origen, &destino) {
            // Si Vantel esta abierto el DLL esta en uso: se avisa y la compilacion sigue.
            println!("cargo:warning=No se pudo copiar pdfium.dll a {}: {e}", destino.display());
        }
    }
}
