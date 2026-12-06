# Cómo contribuir

*(English below)*

¡Gracias por querer ayudar con L4D2MM! Toda ayuda cuenta: reportar un fallo, proponer una idea,
mejorar una traducción o enviar código.

## Reportar un fallo o pedir algo

1. Busca en los [issues](https://github.com/AXC000001/L4D2MM/issues) por si ya lo reportó alguien.
2. Si no, abre uno nuevo con la plantilla que corresponda (*Reportar un fallo* o *Proponer una idea*).
3. Para fallos, cuenta tu sistema (Windows, Linux o Steam Deck), la versión de L4D2MM y los pasos para
   que vuelva a pasar. Si tienes una captura, mejor.

> Si encontraste un problema de **seguridad**, no abras un issue público: lee [SECURITY.md](SECURITY.md).

## Enviar código

1. Haz un *fork* del repositorio y crea una rama para tu cambio.
2. Instala [Rust](https://rustup.rs/) (versión estable). La sección *Compilar desde el código* del
   [README](README.md) explica el resto.
3. Antes de enviar, comprueba que todo pasa:

   ```
   cargo fmt --all
   cargo test --workspace
   ```

4. Abre un *pull request* explicando qué cambia y por qué. Si arregla un issue, escribe `Arregla #número`.

Algunos consejos:

- Mejor varios cambios pequeños que uno enorme.
- Si cambias textos de la interfaz, añádelos en español **y** en inglés.
- Nunca se deben modificar los `.vpk` originales del usuario: la app solo crea su propio `pak01`.

Al contribuir aceptas que tu código se publique bajo la licencia [GPL-3.0](LICENSE) del proyecto y que
sigas el [código de conducta](CODE_OF_CONDUCT.md).

---

## Contributing (English)

Thanks for helping! Search the existing issues first, then open a new one using a template. For code:
fork the repo, create a branch, run `cargo fmt --all` and `cargo test --workspace`, and open a pull
request describing what changed and why. UI text should be added in both Spanish and English. By
contributing you agree to license your work under [GPL-3.0](LICENSE) and to follow the
[code of conduct](CODE_OF_CONDUCT.md). Security problems go through [SECURITY.md](SECURITY.md), not
public issues.
