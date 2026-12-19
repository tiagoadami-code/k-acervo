// Evita abrir uma janela de console extra no Windows na versão final. Não remover.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    k_acervo_lib::run()
}
