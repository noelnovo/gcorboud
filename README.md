# Gisèle Corboud — portafolio en Hugo

Migración ligera del portal `gcorboud.com` a Hugo. Reorganiza el antiguo sitio en galerías de obra, biografía, literatura, críticas y un archivo tipo blog de eventos y comentarios.

## Desarrollo y compilación

Requiere Hugo (probado con Hugo extended 0.169); no necesita Node.js, base de datos ni JavaScript de cliente.

```sh
hugo server
hugo --minify
```

El sitio compilado se genera en `public/` y se puede alojar como archivos estáticos. Las URLs `.html` originales se mantienen mediante aliases.

## Despliegue de desarrollo (GitOps)

- URL interna: <https://gcorboud.int.downops.win/>.
- Cada push a `dev` en GitLab ejecuta la validación Hugo, construye una imagen
  `dev-<VERSION>-<commit>` y la publica en Harbor (`gcorboud/gcorboud`).
- La CI actualiza `k8s/dev/deployment.yaml`, notifica el webhook de ArgoCD y
  refleja la rama completa en GitHub. No hay un script de sondeo del registry.
- ArgoCD aplica `k8s/dev` desde `dev` en el namespace `gcorboud-dev`; Kubernetes
  sustituye el pod cuando cambia la referencia de imagen y comprueba `/healthz`.
- Las credenciales de CI, descarga de imágenes y acceso GitOps proceden de Vault.
  El token de acceso a Vault de CI es una variable protegida contra exposición en
  los logs; los SecretID de AppRole se crean fuera de Git. No añadir secretos al repo.
- `main` está reservado para producción. No hay un despliegue de producción activo.

### Secretos en Vault

El motor KV-v2 dedicado es `gcorboud/`, con carpetas separadas para este sitio y
Siarmonia. Este repo usa `gcorboud/gcorboud/harbor-ci`,
`gcorboud/gcorboud/harbor-pull`, `gcorboud/gcorboud/github` y
`gcorboud/gcorboud/gitops`. Cada consumidor mantiene una política de lectura
limitada a sus rutas. Los tokens de acceso de CI y los SecretID de AppRole siguen
siendo credenciales de arranque fuera de Git; no se incluyen en las imágenes.

## Estructura

```text
content/       páginas, galerías, críticas y publicaciones en Markdown
layouts/       plantillas Hugo
assets/css/    estilos responsive
static/images/ imágenes originales del portafolio
hugo.toml      menús y configuración
```

Los textos e imágenes provienen del sitio original y pertenecen a sus respectivos autores. Se han reorganizado para la nueva estructura; algunas erratas del sitio legado pueden mantenerse.

## Alcance y límites

- Se migraron las 32 páginas HTML accesibles que encontró el rastreo, reorganizadas como páginas, galerías, críticas y publicaciones.
- Se conservaron las imágenes descargadas y las rutas antiguas mediante redirecciones.
- No se reproducen los enlaces de ejemplo de osCommerce, registro, compra ni recursos `file:///C:/...` que ya estaban rotos en el original.
- El espacio del lector es un archivo de comentarios, no un formulario activo. Los precios, contactos y afirmaciones del archivo son históricos y no se han verificado como información vigente.
- Las entradas anuales de 2007–2010 se agrupan por año; el 31 de diciembre usado en sus metadatos es una fecha de ordenación, no la fecha de todos los actos.
- El diseño se ha reconstruido con fondo oscuro, acentos violeta y un layout responsive; no es una réplica píxel a píxel de las tablas antiguas.
