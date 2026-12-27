<div align="center">

# <img src="data/icons/hicolor/scalable/apps/io.github.oyogi.Rabisco.svg" alt="" width="52" align="middle"> Rabisco

**Encontre uma foto com um esboço, uma descrição ou outra imagem.**

![Flatpak · x86_64](https://img.shields.io/badge/Flatpak-x86__64-4a86cf?logo=flatpak&logoColor=white)
[![Versão](https://img.shields.io/github/v/release/oyogi/rabisco?color=1a5fb4&label=vers%C3%A3o)](https://github.com/oyogi/rabisco/releases/latest)
[![CI](https://github.com/oyogi/rabisco/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/oyogi/rabisco/actions/workflows/ci.yml)
[![Licença MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-1a5fb4)](LICENSE)

[**Baixar para Linux**](https://github.com/oyogi/rabisco/releases/latest/download/rabisco.flatpak) · [Instalação](#instalação) · [Guia em inglês](docs/guide.md) · [English](README.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="data/screenshots/main-dark.png">
  <img src="data/screenshots/main.png" width="720" alt="À esquerda, o esboço de um notebook. À direita, as fotos encontradas mostram notebooks sobre mesas de madeira.">
</picture>

<sub><em>Figura 1. Do esboço às fotos. Source: Yogi Nam (2026).</em></sub>

</div>

## Instalação

No Linux x86_64, abra `rabisco.flatpak` no **GNOME Software** e escolha
**Instalar**. Se preferir o terminal, rode o comando na pasta do download.

```sh
flatpak install --user ./rabisco.flatpak
```

[Configurar o Flatpak](https://flathub.org/setup) · [Novidades e soma de verificação](https://github.com/oyogi/rabisco/releases/latest)

## Como buscar

Ao abrir o Rabisco pela primeira vez, ele cria um índice da pasta **Imagens**.
Para incluir outra pasta, acesse **Preferências → Pastas**. A busca funciona
offline e o Flatpak não tem acesso à rede.

Lembra de um notebook sobre uma mesa de madeira? Experimente uma destas buscas.

- **Desenhe** a tela e o teclado, pinte a mesa de marrom e deixe em branco o que esqueceu.
- **Digite** “notebook sobre uma mesa de madeira” para buscar só pelo texto ou refinar o esboço.
- **Arraste uma foto** ou cole uma captura de tela para [encontrar imagens parecidas](docs/guide.md#find-a-picture).

Os resultados mudam enquanto você desenha. Clique em uma imagem para abri-la.
Use **Onde buscar** para restringir os resultados a uma pasta.

[Atalhos](docs/guide.md#shortcuts) · [Formatos](docs/guide.md#picture-formats) · [Arquivos do GNOME](docs/guide.md#gnome-files) · [Privacidade](docs/guide.md#privacy)

## Como funciona

O índice local ocupa cerca de 2 KB por foto. O SigLIP 2 associa textos e
imagens pelo assunto. Para fotos e desenhos, o mecanismo de busca em Rust
também compara os contornos e a posição das cores.

No [teste com 1.250 desenhos e 2.501 fotos](docs/benchmarks.md#protocol),
a foto original apareceu **entre os dez primeiros resultados em 59% das buscas**.

[Arquitetura](docs/architecture.md) · [Linha de comando](docs/architecture.md#command-line) · [Resultados](docs/benchmarks.md) · [Créditos](docs/guide.md#credits)

[Como contribuir](CONTRIBUTING.md) · [Relatar um problema](https://github.com/oyogi/rabisco/issues/new?template=bug.yml) · [Segurança](SECURITY.md) · [Licença MIT](LICENSE)
