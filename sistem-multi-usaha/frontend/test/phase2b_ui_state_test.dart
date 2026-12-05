import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';
import 'package:frontend_multi_usaha/models/usaha.dart';
import 'package:frontend_multi_usaha/providers/auth_provider.dart';
import 'package:frontend_multi_usaha/providers/pos_provider.dart';
import 'package:frontend_multi_usaha/providers/produk_provider.dart';
import 'package:frontend_multi_usaha/providers/usaha_provider.dart';
import 'package:frontend_multi_usaha/screens/pos_screen.dart';
import 'package:frontend_multi_usaha/services/token_storage.dart';

class _MemTokenStore implements TokenStore {
  String? token;
  @override
  Future<String?> read() async => token;
  @override
  Future<void> write(String value) async => token = value;
  @override
  Future<void> clear() async => token = null;
}

class _StubUsahaProvider extends UsahaProvider {
  _StubUsahaProvider(this._units) : super();
  final List<UsahaModel> _units;

  @override
  List<UsahaModel> get rawDaftarUsaha => _units;

  @override
  List<UsahaModel> get daftarUsaha => _units;

  @override
  List<UsahaModel> getDaftarUsahaForUser(
      List<int> unitAksesIds, bool isOwnerOrAuditor) {
    if (isOwnerOrAuditor) return _units;
    if (unitAksesIds.isEmpty) return const [];
    return _units.where((u) => unitAksesIds.contains(u.id)).toList();
  }

  @override
  Future<void> fetchUsahaFromApi() async {}
}

class _StubProdukProvider extends ProdukProvider {
  @override
  Future<void> fetchProdukFromApi({int? unitId}) async {}
}

class _StubPosProvider extends PosProvider {
  @override
  Future<void> initShiftStatus(int unitId) async {}

  @override
  Future<void> loadActiveOrders(int unitId) async {}
}

void main() {
  test('UsahaProvider.getDaftarUsahaForUser menolak akses saat unitAksesIds kosong untuk non-owner', () {
    final prov = UsahaProvider();
    expect(prov.getDaftarUsahaForUser(const [], false), isEmpty);
  });

  test('AuthProvider.logout membersihkan auditLogs, menaikkan sessionEpoch, dan mempertahankan errorMessage', () {
    TokenStorage.store = _MemTokenStore()..token = 'tok-1';
    final auth = AuthProvider(get: (_) async => {'status': 'success', 'data': []});
    final initialEpoch = auth.sessionEpoch;
    auth.addAuditLog('TEST', 'AUTH', 'a@b.c', 'detail');
    expect(auth.auditLogs, isNotEmpty);

    auth.logout(errorMessage: 'Sesi berakhir. Silakan login kembali.');

    expect(auth.auditLogs, isEmpty);
    expect(auth.penggunaList, isEmpty);
    expect(auth.sessionEpoch, greaterThan(initialEpoch));
    expect(auth.lastError, 'Sesi berakhir. Silakan login kembali.');
  });

  testWidgets('PosScreen tidak crash DropdownButton saat activeUnitId awal = 0', (tester) async {
    tester.view.physicalSize = const Size(1440, 900);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    TokenStorage.store = _MemTokenStore()..token = 'tok-kasir';
    final auth = AuthProvider(
      get: (_) async => {
        'status': 'success',
        'data': {
          'id': 7,
          'nama': 'Kasir Satu',
          'email': 'kasir@test.local',
          'peran': 'kasir',
          'owner_id': 1,
          'unit_akses_ids': [3],
        },
      },
    );
    await auth.restoreSession();

    final usahaProv = _StubUsahaProvider([
      UsahaModel(
        id: 3,
        nama: 'Kedai Kopi Utama',
        jenisUsaha: 'F&B',
        lokasi: 'Jakarta',
        kategoriPortofolio: 'Star',
        pendapatanBulanIni: 0,
        pengeluaranBulanIni: 0,
        pertumbuhanPersen: 0,
        status: true,
        hasPos: true,
      ),
    ]);
    final produkProv = _StubProdukProvider();
    final posProv = _StubPosProvider();
    expect(posProv.activeUnitId, 0);

    await tester.pumpWidget(
      MultiProvider(
        providers: [
          ChangeNotifierProvider<AuthProvider>.value(value: auth),
          ChangeNotifierProvider<UsahaProvider>.value(value: usahaProv),
          ChangeNotifierProvider<ProdukProvider>.value(value: produkProv),
          ChangeNotifierProvider<PosProvider>.value(value: posProv),
        ],
        child: const MaterialApp(home: PosScreen()),
      ),
    );
    await tester.pumpAndSettle();

    expect(posProv.activeUnitId, 3);
    expect(find.textContaining('Kedai Kopi Utama'), findsOneWidget);
  });
}
