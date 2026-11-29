# Gisèle Corboud — portafolio en Hugo

Migración ligera del portal `gcorboud.com` a Hugo. Reorganiza el antiguo sitio en galerías de obra, biografía, literatura, críticas y un archivo tipo blog de eventos y comentarios.

## Desarrollo y compilación

El archivo artístico usa Hugo (probado con Hugo extended 0.169). La sección
dinámica «Buenos días» añade un servicio Python y SQLite persistente; no utiliza
IA ni necesita una sesión humana para publicar.

```sh
hugo server
hugo --minify
```

El sitio compilado se genera en `public/` y se puede alojar como archivos estáticos. Las URLs `.html` originales se mantienen mediante aliases.

## Despliegue de desarrollo (GitOps)

- URL interna: <https://gcorboud.int.downops.win/>.
- Cada push a `dev` en GitLab ejecuta la validación Hugo, construye una imagen
  `dev-<VERSION>-<commit>` y la publica en Harbor (`gcorboud/gcorboud`).
- La CI fija los digests en `k8s/dev/kustomization.yaml`, notifica el webhook de ArgoCD y
  refleja la rama completa en GitHub. No hay un script de sondeo del registry.
- ArgoCD aplica `k8s/dev` desde `dev` en el namespace `gcorboud-dev`; Kubernetes
  sustituye el pod cuando cambia la referencia de imagen y comprueba `/healthz`.
- Las credenciales de CI, descarga de imágenes y acceso GitOps proceden de Vault.
  La publicación utiliza OIDC de GitLab; el acceso GitOps y la descarga de dev
  conservan sus AppRoles existentes. Los nuevos lectores usan JWT proyectados.
  Los SecretID de AppRole se crean fuera de Git. No añadir secretos al repo.
- Producción: <https://gcorboud.com/>. Se prepara mediante una MR de release
  `dev` → `main`, etiqueta protegida `v<VERSION>` y publicación manual de CI.
  La CI entrega `production-receipt.json` con los digests probados; una MR separada
  fija esas imágenes en `k8s/prod/kustomization.yaml`. Argo `gcorboud-prod` se
  sincroniza manualmente al commit aprobado. Un push a dev nunca publica en prod.
- La CI nueva usa Client JWT/OIDC de GitLab para leer únicamente las credenciales
  Harbor y de espejo de este sitio en Vault. Los tokens periódicos y sus
  renovaciones anteriores se conservan; no son el mecanismo de publicación nuevo.

## Buenos días: publicar desde WhatsApp

Desde el remitente ya autorizado, envía cualquier mensaje de texto; se publica
íntegro, con sus párrafos y saltos de línea:

```text
Título o primera frase

El texto completo.
```

El webhook existente verifica la firma de Meta, el número de negocio y el
remitente antes de encolar el mensaje. Solo `health` se reserva para su
comprobación de WalletTracker; los mensajes en blanco se ignoran. No se envían
respuestas de WhatsApp. El texto se publica íntegro, sin Markdown/HTML
ejecutable ni reescritura. La primera línea sirve de título (máximo 120
caracteres en el título, sin recortar el cuerpo). Límite del servicio: 65.536
caracteres; WhatsApp puede imponer uno menor. La lista muestra 20 entradas por
página, **solo con la fecha y el titular**; el texto íntegro queda dentro de
cada artículo enlazado.

El escritor solo escucha por TLS en el servicio ClusterIP privado
`gcorboud-publisher.gcorboud-prod.svc.cluster.local:8443`, ruta
`POST /v1/buenos-dias/posts`. Nginx y Cloudflare NO enrutan esa API. La red solo
admite al pod de WhatsApp y aun así exige un JWT de la cuenta de servicio
`gcorboud-whatsapp-publisher-prod`. Se verifica RS256, issuer, audiencia
`gcorboud-posts-api`, caducidad, cliente, subject y permiso exactos. Dev tiene
otra identidad, otra base de datos y otro certificado; no publica en prod.

El webhook obtiene tokens de acceso de 5 minutos mediante Client Credentials,
los mantiene solo en memoria y los sustituye automáticamente. El secreto
persistente del cliente está en `gcorboud/gcorboud/publisher/prod`; VSO lo proyecta
solo al webhook. El backend NO recibe ese secreto. La CA está en
`gcorboud/gcorboud/publisher/ca`; la clave de firma se mantiene interna en Vault
PKI `gcorboud-pki`. VSO renueva automáticamente los certificados de 7 días y el
backend los recarga sin reiniciarse. Nunca desactivar la verificación TLS.

El DNS del clúster devolvía de forma intermitente `10.2.0.10` para el issuer
público de Keycloak, causando errores de conexión. Solo los pods de Gcorboud y
WhatsApp fijan sus dos IPv4 públicas verificadas mediante `hostAliases` en las
declaraciones versionadas. El nombre HTTPS, SNI, issuer y validación de
certificado se mantienen; no se ha cambiado CoreDNS/AdGuard ni se usa TLS
inseguro. Revisar esas direcciones si cambia la publicación pública de Keycloak.

Los IDs de mensajes se hashean y son claves de idempotencia: el mismo mensaje
no duplica entradas aunque se reintente. Reutilizar un ID con otro texto da 409.
Límite adicional de publicación: 30 entradas/hora. El webhook reintenta fallos
durante hasta 24 horas; después marca el trabajo fallido. El cuerpo temporal de
la cola se borra al completar o agotar reintentos; no se registra en logs.
Los posts se conservan en el PVC `buenos-dias` (dev/prod separados). No hay
borrado/edición pública ni copias programadas de aplicaciones: solo Vault tiene
backup Kubernetes. La pérdida del disco/nodo puede perder artículos.

### Pruebas del escritor

```sh
python3 -m venv .venv
.venv/bin/pip install -r publisher/requirements.txt
PYTHONPATH=publisher .venv/bin/python -m unittest discover -s publisher -p 'test_*.py'
```

Las pruebas usan claves y datos sintéticos, incluyendo firma falsa, token
caducado, otra audiencia/identidad/permiso, XSS, contenido largo, persistencia,
idempotencia y límites. Las pruebas automáticas no solicitan credenciales de producción.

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

## Arquitectura (visión DevOps / portfolio)

Gcorboud es un sitio estático en Hugo servido desde Kubernetes, con un pequeño
servicio Python para "Buenos días" que acepta publicaciones desde un remitente
autorizado de WhatsApp y las renderiza dinámicamente. Los títulos se generan
automáticamente con un agente OpenCode (Beam Free).

### Flujo de publicación (Buenos días)

```mermaid
flowchart LR
    WA[WhatsApp] -->|webhook| Bot[WhatsApp Bot]
    Bot -->|HTTPS + JWT| Pub[Publisher]
    Pub -->|genera título| OC[OpenCode / Beam Free]
    Pub -->|guarda| DB[(SQLite PVC)]
    Visitor[Visitante] -->|HTTPS| CF[Cloudflare]
    CF --> Nginx[Nginx + Hugo]
    Nginx -->|proxy /buenos-dias/| Pub
    Pub -->|lee| DB
```

### Entrega (GitOps)

```mermaid
flowchart LR
    Dev[Push a dev] --> CI[GitLab CI]
    CI -->|build + test| Harbor[Harbor registry]
    Harbor -->|digest pin| GitOps[k8s manifests]
    GitOps --> Argo[ArgoCD]
    Argo --> K8s[Kubernetes]
    K8s -->|healthz| OK[Ready]
```

### Puntos clave
- **Estático + dinámico**: Hugo genera el sitio; el publisher sirve solo la sección "Buenos días" desde SQLite.
- **Privado por diseño**: la API de escritura (`:8443`) no está expuesta públicamente; solo el bot la alcanza por red interna con JWT.
- **Imágenes embebidas**: se almacenan en SQLite y se sirven como base64 (evita rutas bloqueadas por el edge).
- **Títulos con IA**: un agente OpenCode (Beam Free) genera títulos concisos; fallback a la primera línea si falla.
- **CI/CD**: imágenes inmutables en Harbor, digest pinning, ArgoCD sync manual a producción.
- **Secretos**: Vault (KV-v2) con políticas least-privilege; VSO proyecta credenciales; nada en Git.
- **Multi-remitente**: allowlist configurable (tú + tu abuela).

## Alcance y límites

- Se migraron las 32 páginas HTML accesibles que encontró el rastreo, reorganizadas como páginas, galerías, críticas y publicaciones.
- Se conservaron las imágenes descargadas y las rutas antiguas mediante redirecciones.
- No se reproducen los enlaces de ejemplo de osCommerce, registro, compra ni recursos `file:///C:/...` que ya estaban rotos en el original.
- El espacio del lector es un archivo de comentarios, no un formulario activo. Los precios, contactos y afirmaciones del archivo son históricos y no se han verificado como información vigente.
- Las entradas anuales de 2007–2010 se agrupan por año; el 31 de diciembre usado en sus metadatos es una fecha de ordenación, no la fecha de todos los actos.
- El diseño se ha reconstruido con fondo oscuro, acentos violeta y un layout responsive; no es una réplica píxel a píxel de las tablas antiguas.
