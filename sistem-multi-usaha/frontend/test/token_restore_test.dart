import 'package:flutter_test/flutter_test.dart';
import 'package:frontend_multi_usaha/main.dart';
import 'package:frontend_multi_usaha/models/user_model.dart';
import 'package:frontend_multi_usaha/providers/auth_provider.dart';
import 'package:frontend_multi_usaha/screens/ai_hub_screen.dart';
import 'package:frontend_multi_usaha/screens/dashboard_screen.dart';
import 'package:frontend_multi_usaha/screens/gudang_screen.dart';
import 'package:frontend_multi_usaha/screens/laporan_screen.dart';
import 'package:frontend_multi_usaha/screens/manager_dashboard_screen.dart';
import 'package:frontend_multi_usaha/screens/permintaan_stok_screen.dart';
import 'package:frontend_multi_usaha/services/api_service.dart';
import 'package:frontend_multi_usaha/services/token_storage.dart';

class _FakeStore implements TokenStore {
  String? value;
  bool cleared = false;

  @override
  Future<String?> read() async => value;

  @override
  Future<void> write(String token) async => value = token;

  @override
  Future<void> clear() async {
    value = null;
    cleared = true;
  }
}

Map<String, dynamic> _me({String peran = 'owner', List<int> units = const []}) => {
      'status': 'success',
      'data': {
        'id': 1,
        'nama': 'Owner Satu',
        'email': 'owner@example.com',
        'peran': peran,
        'owner_id': 1,
        'tier': 'enterprise',
        'sisa_kuota_ai': 250,
        'unit_akses_ids': units,
      },
    };

void main() {
  test('restoreSession restores user from stored token', () async {
    final store = _FakeStore()..value = 'token-abc';
    TokenStorage.store = store;

    final provider = AuthProvider(get: (_) async => _me());
    await provider.restoreSession();

    expect(provider.isRestoring, false);
    expect(provider.isAuthenticated, true);
    expect(ApiService.authToken, 'token-abc');
    expect(provider.currentUser?.email, 'owner@example.com');
    expect(provider.currentUser?.role, UserRole.owner);
  });

  test('restoreSession clears token when /auth/me rejects', () async {
    final store = _FakeStore()..value = 'token-bad';
    TokenStorage.store = store;

    final provider = AuthProvider(
      get: (_) async => {'status': 'error', 'statusCode': 401},
    );
    await provider.restoreSession();

    expect(provider.isAuthenticated, false);
    expect(ApiService.authToken, null);
    expect(store.cleared, true);
  });

  test('logout clears stored token', () async {
    final store = _FakeStore()..value = 'token-x';
    TokenStorage.store = store;

    final provider = AuthProvider(get: (_) async => _me());
    await provider.restoreSession();
    provider.logout();

    expect(provider.isAuthenticated, false);
    expect(store.value, null);
  });

  test('restoreSession auto-selects first accessible unit for kepala_gudang', () async {
    final store = _FakeStore()..value = 'token-gudang';
    TokenStorage.store = store;

    final provider = AuthProvider(
      get: (_) async => _me(peran: 'kepala_gudang', units: const [12, 15]),
    );
    await provider.restoreSession();

    expect(provider.isAuthenticated, true);
    expect(provider.currentUser?.role, UserRole.kepalaGudang);
    expect(provider.currentUser?.role.label, 'Kepala Gudang');
    expect(provider.selectedUnitId, 12);
    expect(provider.sessionEpoch, greaterThan(0));
  });

  test('resolveInitialScreenForRole restores authorized route and guards unauthorized ones', () {
    expect(resolveInitialScreenForRole(UserRole.owner, 'laporan'), isA<LaporanScreen>());
    expect(resolveInitialScreenForRole(UserRole.owner, 'permintaan_stok'), isA<PermintaanStokScreen>());
    expect(resolveInitialScreenForRole(UserRole.owner, 'ai_hub'), isA<AiHubScreen>());
    expect(resolveInitialScreenForRole(UserRole.owner, null), isA<DashboardScreen>());

    // Non-owner tidak boleh loncat ke halaman khusus owner lewat savedRoute
    expect(resolveInitialScreenForRole(UserRole.manager, 'ai_hub'), isA<ManagerDashboardScreen>());
    expect(resolveInitialScreenForRole(UserRole.manager, 'users'), isA<ManagerDashboardScreen>());
    expect(resolveInitialScreenForRole(UserRole.manager, 'permintaan_stok'), isA<PermintaanStokScreen>());
    expect(resolveInitialScreenForRole(UserRole.kepalaGudang, 'laporan'), isA<GudangScreen>());
    expect(resolveInitialScreenForRole(UserRole.kepalaGudang, 'permintaan_stok'), isA<PermintaanStokScreen>());
  });
}
