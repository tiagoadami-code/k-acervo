//! Pré-visualização de documentos: páginas de PDF desenhadas como imagem pelo PDFium e
//! imagens (JPG, PNG...) entregues como estão. Só lê o arquivo: nada é alterado.

use crate::conteudo::LeitorPdf;
use crate::varredura::somente_na_nuvem;
use image::codecs::jpeg::JpegEncoder;
use image::ExtendedColorType;
use pdfium_render::prelude::*;
use serde::Serialize;
use std::path::Path;

/// Maior largura de página desenhada, em pixels.
pub const LARGURA_MAXIMA: u32 = 3000;
/// Maior altura de página desenhada, em pixels (evita imagens gigantes de páginas compridas).
const ALTURA_MAXIMA: u32 = 6000;
/// Imagens maiores que isso não são mostradas (em bytes).
const IMAGEM_MAXIMA: u64 = 60 * 1024 * 1024;

/// Extensões de imagem que a tela sabe mostrar, com o tipo MIME.
const IMAGENS: [(&str, &str); 7] = [
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("png", "image/png"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("bmp", "image/bmp"),
    ("svg", "image/svg+xml"),
];

#[derive(Debug, Serialize, PartialEq)]
pub struct InfoPrevia {
    /// "pdf", "imagem" ou "nenhum" (formato sem pré-visualização).
    pub tipo: &'static str,
    pub paginas: usize,
    /// Largura e altura de cada página, em pontos (para reservar o espaço antes de desenhar).
    pub tamanhos: Vec<[f32; 2]>,
    /// O arquivo está só na nuvem (OneDrive/Drive): mostrar faz o Windows baixá-lo.
    pub na_nuvem: bool,
    /// Motivo de não ser possível mostrar (protegido por senha, ilegível...).
    pub erro: Option<String>,
}

fn extensao(caminho: &Path) -> String {
    caminho.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Tipo MIME da imagem, se o arquivo for uma imagem que a tela sabe mostrar.
pub fn mime_imagem(caminho: &Path) -> Option<&'static str> {
    let ext = extensao(caminho);
    IMAGENS.iter().find(|(e, _)| *e == ext).map(|(_, m)| *m)
}

fn vazia(tipo: &'static str, na_nuvem: bool, erro: Option<String>) -> InfoPrevia {
    InfoPrevia { tipo, paginas: 0, tamanhos: Vec::new(), na_nuvem, erro }
}

/// Diz se o documento pode ser mostrado e, no PDF, quantas páginas tem e o tamanho delas.
/// Arquivo só na nuvem não é aberto aqui (abrir faria o Windows baixá-lo).
pub fn info(leitor: &LeitorPdf, caminho: &Path, abrir_da_nuvem: bool) -> InfoPrevia {
    let ext = extensao(caminho);
    let tipo = if ext == "pdf" {
        "pdf"
    } else if mime_imagem(caminho).is_some() {
        "imagem"
    } else {
        return vazia("nenhum", false, None);
    };
    let meta = match std::fs::metadata(caminho) {
        Ok(m) => m,
        Err(_) => return vazia(tipo, false, Some("O arquivo não foi encontrado.".into())),
    };
    let na_nuvem = somente_na_nuvem(caminho, &meta);
    if na_nuvem && !abrir_da_nuvem {
        return vazia(tipo, true, None);
    }
    if tipo == "imagem" {
        if meta.len() > IMAGEM_MAXIMA {
            return vazia(tipo, na_nuvem, Some("Imagem grande demais para pré-visualizar.".into()));
        }
        return InfoPrevia { tipo, paginas: 1, tamanhos: Vec::new(), na_nuvem, erro: None };
    }
    let Some(pdfium) = leitor.pdfium() else {
        return vazia(tipo, na_nuvem, Some(leitor.falha.clone().unwrap_or_default()));
    };
    let doc = match pdfium.load_pdf_from_file(caminho, None) {
        Ok(d) => d,
        Err(e) => return vazia(tipo, na_nuvem, Some(motivo(&e))),
    };
    let tamanhos: Vec<[f32; 2]> = doc
        .pages()
        .page_sizes()
        .unwrap_or_default()
        .iter()
        .map(|r| [r.width().value, r.height().value])
        .collect();
    InfoPrevia { tipo, paginas: tamanhos.len(), tamanhos, na_nuvem, erro: None }
}

fn motivo(e: &PdfiumError) -> String {
    match e {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
            "PDF protegido por senha: abra no programa padrão para ver.".into()
        }
        e => format!("Não foi possível abrir o PDF: {e}"),
    }
}

/// Recusa o arquivo só na nuvem quando a pessoa não pediu para baixá-lo.
fn conferir_nuvem(caminho: &Path, abrir_da_nuvem: bool) -> Result<(), String> {
    let meta = std::fs::metadata(caminho).map_err(|_| "O arquivo não foi encontrado.".to_string())?;
    if somente_na_nuvem(caminho, &meta) && !abrir_da_nuvem {
        return Err(NA_NUVEM.into());
    }
    Ok(())
}

const NA_NUVEM: &str = "Este arquivo está só na nuvem: peça “Baixar e mostrar” para vê-lo.";

/// Lê a imagem para a pré-visualização e devolve o conteúdo e o tipo MIME.
/// Arquivo só na nuvem só é lido (e baixado) com `abrir_da_nuvem`.
pub fn ler_imagem(caminho: &Path, abrir_da_nuvem: bool) -> Result<(Vec<u8>, &'static str), String> {
    let mime = mime_imagem(caminho).ok_or("Este documento não é uma imagem.")?;
    conferir_nuvem(caminho, abrir_da_nuvem)?;
    let bytes = std::fs::read(caminho).map_err(|e| format!("Não foi possível ler o arquivo: {e}"))?;
    Ok((bytes, mime))
}

/// Desenha uma página do PDF (a primeira é a 1) na largura pedida e devolve um JPEG.
/// Arquivo só na nuvem só é aberto (e baixado) com `abrir_da_nuvem`.
pub fn desenhar_pagina(
    leitor: &LeitorPdf,
    caminho: &Path,
    pagina: usize,
    largura: u32,
    abrir_da_nuvem: bool,
) -> Result<Vec<u8>, String> {
    conferir_nuvem(caminho, abrir_da_nuvem)?;
    let pdfium = leitor.pdfium().ok_or_else(|| leitor.falha.clone().unwrap_or_default())?;
    let doc = pdfium.load_pdf_from_file(caminho, None).map_err(|e| motivo(&e))?;
    let indice = pagina.checked_sub(1).ok_or("Página inválida.")?;
    let indice = PdfPageIndex::try_from(indice).map_err(|_| "Página inválida.")?;
    let pagina = doc.pages().get(indice).map_err(|_| "Página inexistente.".to_string())?;
    let largura = largura.clamp(100, LARGURA_MAXIMA);
    let config = PdfRenderConfig::new()
        .set_target_width(largura as Pixels)
        .set_maximum_height(ALTURA_MAXIMA as Pixels)
        .render_form_data(true);
    let bitmap = pagina.render_with_config(&config).map_err(|e| format!("Erro ao desenhar a página: {e}"))?;
    let (w, h) = (bitmap.width() as u32, bitmap.height() as u32);
    let rgba = bitmap.as_rgba_bytes();
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut saida = Vec::with_capacity(rgb.len() / 8);
    JpegEncoder::new_with_quality(&mut saida, 85)
        .encode(&rgb, w, h, ExtendedColorType::Rgb8)
        .map_err(|e| format!("Erro ao gerar a imagem: {e}"))?;
    Ok(saida)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::conteudo::testes::{leitor, leitor_vazio, pdf_com_paginas};
    use std::fs;

    #[test]
    fn formatos_sem_previa_e_imagens() {
        let pasta = tempfile::tempdir().unwrap();
        let txt = pasta.path().join("nota.txt");
        fs::write(&txt, "oi").unwrap();
        let png = pasta.path().join("Foto Ação º.PNG");
        fs::write(&png, [137, 80, 78, 71]).unwrap();
        let l = leitor_vazio();
        assert_eq!(info(&l, &txt, false).tipo, "nenhum");
        let i = info(&l, &png, false);
        assert_eq!((i.tipo, i.paginas, i.erro.clone()), ("imagem", 1, None));
        assert_eq!(mime_imagem(&png), Some("image/png"));
        let sumiu = info(&l, &pasta.path().join("x.pdf"), false);
        assert!(sumiu.erro.is_some());
    }

    #[test]
    fn imagem_so_na_nuvem_espera_o_pedido_para_baixar() {
        let pasta = tempfile::tempdir().unwrap();
        let png = pasta.path().join("Foto – nº 2.png");
        fs::write(&png, [137, 80, 78, 71]).unwrap();
        let l = leitor_vazio();
        crate::varredura::nuvem_de_teste::marcar(&png);
        let i = info(&l, &png, false);
        assert_eq!((i.tipo, i.paginas, i.na_nuvem, i.erro.clone()), ("imagem", 0, true, None));
        assert!(ler_imagem(&png, false).is_err(), "sem o pedido, a imagem não é lida");

        // A pessoa clicou em "Baixar e mostrar".
        let i = info(&l, &png, true);
        assert_eq!((i.tipo, i.paginas, i.na_nuvem), ("imagem", 1, true));
        let (bytes, mime) = ler_imagem(&png, true).unwrap();
        assert_eq!((bytes.len(), mime), (4, "image/png"));
        crate::varredura::nuvem_de_teste::desmarcar(&png);

        assert!(ler_imagem(&png, false).is_ok(), "no disco, não precisa de pedido");
    }

    #[test]
    fn pdf_so_na_nuvem_nao_e_aberto_sem_pedido() {
        let pasta = tempfile::tempdir().unwrap();
        let pdf = pasta.path().join("a.pdf");
        fs::write(&pdf, "qualquer").unwrap();
        let l = leitor_vazio();
        crate::varredura::nuvem_de_teste::marcar(&pdf);
        let i = info(&l, &pdf, false);
        assert_eq!((i.paginas, i.na_nuvem, i.erro.clone()), (0, true, None));
        assert_eq!(desenhar_pagina(&l, &pdf, 1, 400, false).unwrap_err(), NA_NUVEM);
        crate::varredura::nuvem_de_teste::desmarcar(&pdf);
    }

    #[test]
    fn desenha_paginas_do_pdf() {
        let Some(l) = leitor() else { return };
        let pasta = tempfile::tempdir().unwrap();
        let pdf = pasta.path().join("Relatório – nº 1.pdf");
        fs::write(&pdf, pdf_com_paginas(l, &["primeira", "segunda", "terceira"])).unwrap();
        let i = info(l, &pdf, false);
        assert_eq!((i.tipo, i.paginas, i.erro.clone()), ("pdf", 3, None));
        // A4 em pontos: 595 x 842.
        assert!((i.tamanhos[0][0] - 595.0).abs() < 2.0 && (i.tamanhos[0][1] - 842.0).abs() < 2.0);
        let jpeg = desenhar_pagina(l, &pdf, 2, 400, false).unwrap();
        assert_eq!(&jpeg[..3], &[0xFF, 0xD8, 0xFF], "deve ser um JPEG");
        assert!(desenhar_pagina(l, &pdf, 4, 400, false).is_err());
        assert!(desenhar_pagina(l, &pdf, 0, 400, false).is_err());
        // Arquivo que não é PDF de verdade.
        let falso = pasta.path().join("falso.pdf");
        fs::write(&falso, "não sou pdf").unwrap();
        assert!(info(l, &falso, false).erro.is_some());
    }
}
