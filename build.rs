fn main() {
    // Incrusta el icono en el exe: barra de tareas, Explorador y accesos directos.
    embed_resource::compile("vantel.rc", embed_resource::NONE);
}
