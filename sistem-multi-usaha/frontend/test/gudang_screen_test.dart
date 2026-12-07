import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';
import 'package:frontend_multi_usaha/models/gudang_model.dart';
import 'package:frontend_multi_usaha/models/produk.dart';
import 'package:frontend_multi_usaha/models/usaha.dart';
import 'package:frontend_multi_usaha/providers/auth_provider.dart';
import 'package:frontend_multi_usaha/providers/gudang_provider.dart';
import 'package:frontend_multi_usaha/providers/produk_provider.dart';
import 'package:frontend_multi_usaha/providers/usaha_provider.dart';
import 'package:frontend_multi_usaha/screens/gudang_screen.dart';
import 'package:frontend_multi_usaha/services/token_storage.dart';

class _MemStore implements TokenStore {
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
  _StubProdukProvider(this._items) : super();
  final List<ProdukModel> _items;
  int? lastFetchedUnitId;

  @override
  List<ProdukModel> get daftarProduk => _items;

  @override
  Future<void> fetchProdukFromApi({int? unitId}) async {
    lastFetchedUnitId = unitId;
  }
}

class _StubGudangProvider extends GudangProvider {
  _StubGudangProvider({
    List<TransferStokModel>? transfers,
    List<TransferUnitOption>? units,
  })  : _transfers = transfers ?? const [],
        _units = units ?? const [];

  final List<TransferStokModel> _transfers;
  final List<TransferUnitOption> _units;

  @override
  List<TransferStokModel> get daftarTransfer => _transfers;

  @override
  List<TransferUnitOption> get daftarUnitMitra => _units;

  @override
  Future<void> fetchTransferFromApi({int? unitId}) async {}

  @override
  Future<void> fetchOpnameFromApi({int? unitId}) async {}

  @override
  Future<void> fetchTransferUnitsFromApi() async {}

  @override
  Future<void> fetchMutasiFromApi({int? unitId}) async {}

  @override
  Future<List<UnitTransferProduct>> fetchUnitProductsForTransfer(int unitId) async => const [];
}

void main() {
  testWidgets('GudangScreen untuk admin_gudang auto-load unit, tampil dropdown, dan FAB sinkron saat pindah tab',
      (tester) async {
    TokenStorage.store = _MemStore()..token = 'tok-g';
    final auth = AuthProvider(
      get: (_) async => {
        'status': 'success',
        'data': {
          'id': 9,
          'nama': 'Budi Gudang',
          'email': 'gudang@test.local',
          'peran': 'admin_gudang',
          'owner_id': 1,
          'unit_akses_ids': [5, 6],
        },
      },
    );
    await auth.restoreSession();
    expect(auth.selectedUnitId, 5);

    final usahaProv = _StubUsahaProvider([
      UsahaModel(
        id: 5,
        nama: 'Gudang Barat',
        jenisUsaha: 'Gudang',
        lokasi: 'Bandung',
        pendapatanBulanIni: 0,
        pengeluaranBulanIni: 0,
        pertumbuhanPersen: 0,
        status: true,
        hasPos: false,
        kategoriPortofolio: 'Star',
      ),
      UsahaModel(
        id: 6,
        nama: 'Toko Timur',
        jenisUsaha: 'Retail',
        lokasi: 'Jakarta',
        pendapatanBulanIni: 0,
        pengeluaranBulanIni: 0,
        pertumbuhanPersen: 0,
        status: true,
        hasPos: true,
        kategoriPortofolio: 'Star',
      ),
    ]);
    final produkProv = _StubProdukProvider([
      ProdukModel(
        id: 101,
        unitId: 5,
        nama: 'Beras 5kg',
        sku: 'BRS-5',
        hargaBeli: 50000,
        hargaJual: 65000,
        stok: 20,
        minStok: 5,
      ),
    ]);
    final gudangProv = _StubGudangProvider();

    await tester.pumpWidget(
      MultiProvider(
        providers: [
          ChangeNotifierProvider<AuthProvider>.value(value: auth),
          ChangeNotifierProvider<UsahaProvider>.value(value: usahaProv),
          ChangeNotifierProvider<ProdukProvider>.value(value: produkProv),
          ChangeNotifierProvider<GudangProvider>.value(value: gudangProv),
        ],
        child: const MaterialApp(home: GudangScreen()),
      ),
    );
    await tester.pumpAndSettle();

    expect(produkProv.lastFetchedUnitId, 5);
    expect(find.text('Gudang Barat'), findsOneWidget);
    expect(find.text('Kirim / Minta Stok'), findsOneWidget);

    // Pindah ke tab Stok Opname -> label FAB harus berubah
    await tester.tap(find.text('Stok Opname'));
    await tester.pumpAndSettle();
    expect(find.text('Input Stok Opname'), findsOneWidget);

    // Klik FAB Input Stok Opname -> dialog harus terbuka (tidak silent-return)
    await tester.tap(find.text('Input Stok Opname'));
    await tester.pumpAndSettle();
    expect(find.text('Catat Stok Opname Fisik'), findsOneWidget);
  });

  testWidgets('GudangScreen memisahkan aksi Unit Asal vs Unit Tujuan pada transfer lintas cabang',
      (tester) async {
    TokenStorage.store = _MemStore()..token = 'tok-cabang-b';
    final auth = AuthProvider(
      get: (_) async => {
        'status': 'success',
        'data': {
          'id': 12,
          'nama': 'Manajer Cabang B',
          'email': 'cabangb@test.local',
          'peran': 'manager',
          'owner_id': 1,
          'unit_akses_ids': [6], // hanya akses Unit 6 (Toko Timur)
        },
      },
    );
    await auth.restoreSession();

    final usahaProv = _StubUsahaProvider([
      UsahaModel(
        id: 6,
        nama: 'Toko Timur',
        jenisUsaha: 'Retail',
        lokasi: 'Jakarta',
        pendapatanBulanIni: 0,
        pengeluaranBulanIni: 0,
        pertumbuhanPersen: 0,
        status: true,
        hasPos: true,
        kategoriPortofolio: 'Star',
      ),
    ]);
    final produkProv = _StubProdukProvider(const []);
    final gudangProv = _StubGudangProvider(
      units: const [
        TransferUnitOption(id: 5, nama: 'Gudang Barat'),
        TransferUnitOption(id: 6, nama: 'Toko Timur'),
      ],
      transfers: [
        TransferStokModel(
          id: 1,
          unitAsalId: 5,
          namaUnitAsal: 'Gudang Barat',
          unitTujuanId: 6,
          namaUnitTujuan: 'Toko Timur',
          produkId: 101,
          namaProduk: 'Beras 5kg',
          jumlah: 10,
          waktuKirim: DateTime(2026, 12, 7, 10, 0),
          status: StatusTransfer.pending,
        ),
        TransferStokModel(
          id: 2,
          unitAsalId: 5,
          namaUnitAsal: 'Gudang Barat',
          unitTujuanId: 6,
          namaUnitTujuan: 'Toko Timur',
          produkId: 102,
          namaProduk: 'Gula 1kg',
          jumlah: 5,
          waktuKirim: DateTime(2026, 12, 7, 11, 0),
          status: StatusTransfer.dikirim,
        ),
      ],
    );

    await tester.pumpWidget(
      MultiProvider(
        providers: [
          ChangeNotifierProvider<AuthProvider>.value(value: auth),
          ChangeNotifierProvider<UsahaProvider>.value(value: usahaProv),
          ChangeNotifierProvider<ProdukProvider>.value(value: produkProv),
          ChangeNotifierProvider<GudangProvider>.value(value: gudangProv),
        ],
        child: const MaterialApp(home: GudangScreen()),
      ),
    );
    await tester.pumpAndSettle();

    // Cabang B (hanya Unit Tujuan) TIDAK boleh melihat tombol Setujui/Tolak pada pending transfer dari Gudang Barat
    expect(find.text('Setujui'), findsNothing);
    expect(find.text('Tolak'), findsNothing);
    expect(find.text('Menunggu persetujuan Gudang Barat'), findsOneWidget);

    // Cabang B BOLEH melihat Konfirmasi Diterima pada transfer yang sudah dikirim
    expect(find.text('Konfirmasi Diterima'), findsOneWidget);
  });
}
