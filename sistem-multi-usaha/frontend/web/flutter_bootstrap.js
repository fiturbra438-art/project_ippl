{{flutter_js}}
{{flutter_build_config}}

// Cache-busting otomatis untuk main.dart.js agar CDN (Cloudflare) & browser selalu mengambil bundle terbaru
if (window._flutter && _flutter.buildConfig && Array.isArray(_flutter.buildConfig.builds)) {
  const buildVer = {{flutter_service_worker_version}} || Date.now().toString();
  for (const b of _flutter.buildConfig.builds) {
    if (b && b.mainJsPath && !b.mainJsPath.includes('?')) {
      b.mainJsPath = b.mainJsPath + '?v=' + encodeURIComponent(buildVer);
    }
  }
}

_flutter.loader.load();
