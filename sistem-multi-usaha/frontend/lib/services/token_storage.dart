import 'package:flutter/foundation.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import 'token_storage_stub.dart'
    if (dart.library.js_interop) 'token_storage_web.dart' as web_store;

abstract class TokenStore {
  Future<String?> read();
  Future<void> write(String token);
  Future<void> clear();
}

class SecureTokenStore implements TokenStore {
  static const _key = 'auth_token';
  static const _webKey = 'multi_usaha_auth_token';
  final FlutterSecureStorage _storage = const FlutterSecureStorage();

  @override
  Future<String?> read() async {
    if (kIsWeb) {
      return web_store.readPlatformStorage(_webKey);
    }
    try {
      return await _storage.read(key: _key);
    } catch (_) {
      return null;
    }
  }

  @override
  Future<void> write(String token) async {
    if (kIsWeb) {
      web_store.writePlatformStorage(_webKey, token);
      return;
    }
    try {
      await _storage.write(key: _key, value: token);
    } catch (_) {}
  }

  @override
  Future<void> clear() async {
    if (kIsWeb) {
      web_store.removePlatformStorage(_webKey);
      return;
    }
    try {
      await _storage.delete(key: _key);
    } catch (_) {}
  }
}

class TokenStorage {
  static TokenStore store = SecureTokenStore();
}

/// Menyimpan rute menu terakhir pada platform Web agar saat reload halaman (F5)
/// pengguna tetap login dan kembali ke halaman yang sedang dibuka.
class SessionRouteStorage {
  static const _routeKey = 'multi_usaha_last_route';

  static String? read() {
    if (!kIsWeb) return null;
    return web_store.readPlatformStorage(_routeKey);
  }

  static void save(String route) {
    if (!kIsWeb) return;
    web_store.writePlatformStorage(_routeKey, route);
  }

  static void clear() {
    if (!kIsWeb) return;
    web_store.removePlatformStorage(_routeKey);
  }
}
