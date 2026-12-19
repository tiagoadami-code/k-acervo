import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./App.css";

function App() {
  const [versao, setVersao] = useState("");

  useEffect(() => {
    invoke<string>("versao_app")
      .then(setVersao)
      .catch(() => setVersao("?"));
  }, []);

  return (
    <main className="inicio">
      <h1>K-Acervo</h1>
      <p>Catálogo, classificação e busca de documentos.</p>
      <p className="versao">Versão {versao}</p>
    </main>
  );
}

export default App;
