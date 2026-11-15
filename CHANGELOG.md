# Changelog

## 0.3.1 — Listado compacto de Buenos días

- La lista de Buenos días muestra solo la fecha y el titular, enlazado al
  artículo completo; el texto íntegro deja de repetirse en el listado.
- Ningún archivo de `content/` se modifica y el contenido de cada artículo
  publicado permanece íntegro en su página.

## 0.2.0 — Presentación editorial del archivo

- Formatos de lectura según el contenido: cronología y formación, textos
  literarios y citas, críticas con firmas, agenda de eventos, comentarios,
  fichas de Kuas y artistas, datos de contacto e índices de secciones.
- Ningún archivo de `content/` se modifica. Las plantillas conservan los
  textos, cifras, fechas, enlaces, imágenes y anclas existentes del archivo.
- Pruebas de huellas de los contenidos y de todo el texto visible generado,
  navegación interior nativa, lectura móvil y presentación sin JavaScript.

## Unreleased

- Initial gcorboud dev deployment via GitLab CI, Harbor, Vault, and ArgoCD.
# 0.3.0

- Sección «Buenos días» con lectura pública, texto íntegro y almacenamiento persistente.
- Publicación privada por TLS, cuenta de servicio Keycloak, JWT con permisos exactos e idempotencia.
- Producción gcorboud.com separada de dev; releases con OIDC de CI, digests y sync manual de Argo.
