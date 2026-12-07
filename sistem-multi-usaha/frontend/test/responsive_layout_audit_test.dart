import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';

import 'package:frontend_multi_usaha/models/gudang_model.dart';
import 'package:frontend_multi_usaha/models/laporan.dart';
import 'package:frontend_multi_usaha/models/notifikasi_model.dart';
import 'package:frontend_multi_usaha/models/permintaan_stok_model.dart';
import 'package:frontend_multi_usaha/models/produk.dart';
import 'package:frontend_multi_usaha/models/qris_models.dart';
import 'package:frontend_multi_usaha/models/transaksi.dart';
import 'package:frontend_multi_usaha/models/usaha.dart';
import 'package:frontend_multi_usaha/providers/ai_suite_provider.dart';
import 'package:frontend_multi_usaha/providers/auth_provider.dart';
import 'package:frontend_multi_usaha/providers/chat_ai_provider.dart';
import 'package:frontend_multi_usaha/providers/dashboard_provider.dart';
import 'package:frontend_multi_usaha/providers/forecast_provider.dart';
import 'package:frontend_multi_usaha/providers/gudang_provider.dart';
import 'package:frontend_multi_usaha/providers/laporan_provider.dart';
import 'package:frontend_multi_usaha/providers/notifikasi_provider.dart';
import 'package:frontend_multi_usaha/providers/permintaan_stok_provider.dart';
import 'package:frontend_multi_usaha/providers/portofolio_provider.dart';
import 'package:frontend_multi_usaha/providers/pos_provider.dart';
import 'package:frontend_multi_usaha/providers/produk_provider.dart';
import 'package:frontend_multi_usaha/providers/transaksi_provider.dart';
import 'package:frontend_multi_usaha/providers/usaha_provider.dart';
import 'package:frontend_multi_usaha/screens/ai_hub_screen.dart';
import 'package:frontend_multi_usaha/screens/chat_ai_screen.dart';
import 'package:frontend_multi_usaha/screens/dashboard_screen.dart';
import 'package:frontend_multi_usaha/screens/forecast_screen.dart';
import 'package:frontend_multi_usaha/screens/gudang_screen.dart';
import 'package:frontend_multi_usaha/screens/laporan_screen.dart';
import 'package:frontend_multi_usaha/screens/login_screen.dart';
import 'package:frontend_multi_usaha/screens/manager_dashboard_screen.dart';
import 'package:frontend_multi_usaha/screens/notifikasi_screen.dart';
import 'package:frontend_multi_usaha/screens/permintaan_stok_screen.dart';
import 'package:frontend_multi_usaha/screens/portofolio_screen.dart';
import 'package:frontend_multi_usaha/screens/pos_screen.dart';
import 'package:frontend_multi_usaha/screens/produk_screen.dart';
import 'package:frontend_multi_usaha/screens/transaksi_screen.dart';
import 'package:frontend_multi_usaha/screens/usaha_screen.dart';
import 'package:frontend_multi_usaha/screens/user_management_screen.dart';
import 'package:frontend_multi_usaha/services/token_storage.dart';
import 'package:frontend_multi_usaha/theme/app_theme.dart';
import 'package:frontend_multi_usaha/widgets/qris_payment_dialog.dart';

class _MemTokenStore implements TokenStore {
  String? value;
  @override
  Future<String?> read() async => value;
  @override
  Future<void> write(String token) async => value = token;
  @override
  Future<void> clear() async => value = null;
}

class _StubUsahaProvider extends UsahaProvider {
  _StubUsahaProvider(this._items);
  final List<UsahaModel> _items;
  @override
  List<UsahaModel> get rawDaftarUsaha => _items;
  @override
  List<UsahaModel> get daftarUsaha => _items;
  @override
  List<UsahaModel> getDaftarUsahaForUser(List<int> unitAksesIds, bool isOwnerOrAuditor) => _items;
  @override
  Future<void> fetchUsahaFromApi() async {}
}

class _StubProdukProvider extends ProdukProvider {
  _StubProdukProvider(this._items);
  final List<ProdukModel> _items;
  @override
  List<ProdukModel> get daftarProduk => _items;
  @override
  Future<void> fetchProdukFromApi({int? unitId}) async {}
}

class _StubPosProvider extends PosProvider {
  @override
  Future<void> initShiftStatus(int unitId) async {}
  @override
  Future<void> loadActiveOrders(int unitId) async {}
}

class _StubGudangProvider extends GudangProvider {
  _StubGudangProvider(this._transfers, this._opnames);
  final List<TransferStokModel> _transfers;
  final List<StokOpnameModel> _opnames;
  @override
  List<TransferStokModel> get daftarTransfer => _transfers;
  @override
  List<StokOpnameModel> get daftarOpname => _opnames;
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

class _StubPermintaanProvider extends PermintaanStokProvider {
  _StubPermintaanProvider(this._items);
  final List<PermintaanStokModel> _items;
  @override
  List<PermintaanStokModel> get daftarPermintaan => _items;
  @override
  Future<void> fetchPermintaanFromApi({int? unitId}) async {}
}

class _StubTransaksiProvider extends TransaksiProvider {
  _StubTransaksiProvider(this._items);
  final List<TransaksiModel> _items;
  @override
  List<TransaksiModel> get daftarTransaksi => _items;
  @override
  Future<void> fetchTransaksiFromApi({int? unitId, String? jenis}) async {}
}

class _StubLaporanProvider extends LaporanProvider {
  _StubLaporanProvider(this._summary);
  final LaporanSummary _summary;
  @override
  LaporanSummary get summary => _summary;
  @override
  Future<void> fetchLaporanFromApi({
    int? unitId,
    DateTime? tanggalMulai,
    DateTime? tanggalAkhir,
    String? metodePembayaran,
    String? statusTransaksi,
  }) async {}
}

class _StubNotifikasiProvider extends NotifikasiProvider {
  _StubNotifikasiProvider(List<NotifikasiItem> initial) {
    daftarNotifikasi.addAll(initial);
  }
  @override
  Future<void> fetchNotifikasiFromApi() async {}
}

class _StubAiSuiteProvider extends AiSuiteProvider {
  @override
  Future<void> fetchAll({int? unitId}) async {}
}

class _StubForecastProvider extends ForecastProvider {
  @override
  Future<void> load() async {}
}

class _StubPortofolioProvider extends PortofolioProvider {
  @override
  Future<void> fetchPortfolio() async {}
}

class _StubChatProvider extends ChatAiProvider {
  @override
  Future<void> loadConversations() async {}
}

Future<MultiProvider> _buildAppProviders(Widget child) async {
  TokenStorage.store = _MemTokenStore()..value = 'tok-owner';
  final auth = AuthProvider(
    get: (_) async => {
      'status': 'success',
      'data': {
        'id': 1,
        'nama': 'Owner Pengujian Panjang',
        'email': 'owner.pengujian@multiusaha.my.id',
        'peran': 'owner',
        'owner_id': 1,
        'unit_akses_ids': [1, 2],
      },
    },
  );
  await auth.restoreSession();

  final units = [
    UsahaModel(
      id: 1,
      nama: 'Kedai Kopi Nusantara Cabang Utama',
      jenisUsaha: 'F&B Kafe',
      lokasi: 'Jl. Sudirman Jakarta Pusat',
      kategoriPortofolio: 'Star',
      pendapatanBulanIni: 125500000,
      pengeluaranBulanIni: 74200000,
      pertumbuhanPersen: 24.5,
      status: true,
      hasPos: true,
    ),
    UsahaModel(
      id: 2,
      nama: 'Laundry & Servis Express',
      jenisUsaha: 'Jasa',
      lokasi: 'Bandung',
      kategoriPortofolio: 'Cash Cow',
      pendapatanBulanIni: 48000000,
      pengeluaranBulanIni: 22000000,
      pertumbuhanPersen: 12.0,
      status: true,
      hasPos: true,
    ),
  ];

  final products = [
    ProdukModel(
      id: 10,
      unitId: 1,
      nama: 'Es Kopi Susu Gula Aren Spesial Jumbo',
      sku: 'PRD-KOPI-001',
      hargaBeli: 10000,
      hargaJual: 22000,
      stok: 3,
      minStok: 5,
      tipe: 'barang',
      satuan: 'pcs',
    ),
    ProdukModel(
      id: 11,
      unitId: 1,
      nama: 'Cuci Sepatu Deep Clean Premium',
      sku: 'JSA-001',
      hargaBeli: 0,
      hargaJual: 45000,
      stok: 0,
      minStok: 0,
      tipe: 'jasa',
      satuan: 'layanan',
    ),
    ProdukModel(
      id: 12,
      unitId: 1,
      nama: 'Sewa Playstation 5 Ruang VIP',
      sku: 'RNT-PS5',
      hargaBeli: 0,
      hargaJual: 30000,
      stok: 4,
      minStok: 1,
      tipe: 'rental',
      satuan: 'jam',
    ),
  ];

  final posProv = _StubPosProvider()
    ..setActiveUnit(1, units.first.nama)
    ..tambahKeKeranjang(products.first);

  final transfers = [
    TransferStokModel(
      id: 1,
      unitAsalId: 1,
      namaUnitAsal: 'Kedai Kopi Nusantara Cabang Utama',
      unitTujuanId: 2,
      namaUnitTujuan: 'Laundry & Servis Express',
      produkId: 10,
      namaProduk: 'Es Kopi Susu Gula Aren Spesial Jumbo',
      jumlah: 20,
      waktuKirim: DateTime(2026, 12, 6, 10, 0),
      status: StatusTransfer.pending,
    ),
  ];

  final opnames = [
    StokOpnameModel(
      id: 1,
      unitId: 1,
      namaUnit: 'Kedai Kopi Nusantara Cabang Utama',
      productId: 10,
      namaProduk: 'Es Kopi Susu Gula Aren Spesial Jumbo',
      stokSistem: 10,
      stokFisik: 8,
      alasan: 'Kemasan bocor saat penyimpanan',
      tanggal: DateTime(2026, 12, 6, 9, 30),
    ),
  ];

  final permintaan = [
    PermintaanStokModel(
      id: 1,
      unitId: 1,
      productId: 10,
      namaUnit: 'Kedai Kopi Nusantara Cabang Utama',
      pemohon: 'manajer.cabang@multiusaha.my.id',
      namaProduk: 'Es Kopi Susu Gula Aren Spesial Jumbo',
      jumlahDiminta: 25,
      alasan: 'Lonjakan pesanan akhir pekan',
      waktuPengajuan: DateTime(2026, 12, 6, 11, 0),
      status: StatusPermintaanStok.pending,
    ),
  ];

  final trxs = [
    TransaksiModel(
      id: 101,
      unitId: 1,
      namaUnit: 'Kedai Kopi Nusantara Cabang Utama',
      jenis: JenisTransaksi.pemasukan,
      kategori: 'Penjualan POS',
      jumlah: 145000,
      tanggal: DateTime(2026, 12, 6, 12, 15),
      keterangan: 'Order Kasir POS - Es Kopi Susu & Layanan Servis',
    ),
  ];

  final laporanSummary = LaporanSummary(
    totalPemasukan: 173500000,
    totalPengeluaran: 96200000,
    labaOperasional: 77300000,
    marginLabaPersen: 44.6,
    omzetKotor: 180000000,
    diskon: 6500000,
    refund: 1200000,
    omzetBersih: 172300000,
    hpp: 65000000,
    performaUnit: [
      PerformaUnitLaporan(
        namaUnit: 'Kedai Kopi Nusantara Cabang Utama',
        pendapatan: 125500000,
        pengeluaran: 74200000,
        labaBersih: 51300000,
        kontribusiPersen: 66.4,
      ),
    ],
    rincianPengeluaran: [
      KategoriPengeluaran(
        nama: 'Bahan Baku & Operasional Cabang Utama',
        nominal: 65000000,
        persen: 67.6,
      ),
    ],
  );

  final notifs = [
    NotifikasiItem(
      id: 100001,
      judul: 'Permintaan Restok: Es Kopi Susu Gula Aren (+25)',
      pesan: 'Diajukan oleh manajer untuk unit Kedai Kopi Nusantara.',
      jenis: JenisNotifikasi.permintaanStok,
      waktu: DateTime(2026, 12, 6, 11, 0),
    ),
  ];

  return MultiProvider(
    providers: [
      ChangeNotifierProvider<AuthProvider>.value(value: auth),
      ChangeNotifierProvider<DashboardProvider>(create: (_) => DashboardProvider()),
      ChangeNotifierProvider<UsahaProvider>.value(value: _StubUsahaProvider(units)),
      ChangeNotifierProvider<ProdukProvider>.value(value: _StubProdukProvider(products)),
      ChangeNotifierProvider<PosProvider>.value(value: posProv),
      ChangeNotifierProvider<GudangProvider>.value(value: _StubGudangProvider(transfers, opnames)),
      ChangeNotifierProvider<PermintaanStokProvider>.value(value: _StubPermintaanProvider(permintaan)),
      ChangeNotifierProvider<TransaksiProvider>.value(value: _StubTransaksiProvider(trxs)),
      ChangeNotifierProvider<LaporanProvider>.value(value: _StubLaporanProvider(laporanSummary)),
      ChangeNotifierProvider<NotifikasiProvider>.value(value: _StubNotifikasiProvider(notifs)),
      ChangeNotifierProvider<AiSuiteProvider>.value(value: _StubAiSuiteProvider()),
      ChangeNotifierProvider<ForecastProvider>.value(value: _StubForecastProvider()),
      ChangeNotifierProvider<PortofolioProvider>.value(value: _StubPortofolioProvider()),
      ChangeNotifierProvider<ChatAiProvider>.value(value: _StubChatProvider()),
    ],
    child: MaterialApp(
      theme: AppTheme.lightTheme,
      home: child,
    ),
  );
}

void main() {
  final viewports = <String, Size>{
    'Android 360x800': const Size(360, 800),
    'Tablet 768x1024': const Size(768, 1024),
    'Laptop 1024x768': const Size(1024, 768),
    'Web Desktop 1440x900': const Size(1440, 900),
  };

  final screens = <String, Widget Function()>{
    'LoginScreen': () => const LoginScreen(),
    'DashboardScreen': () => const DashboardScreen(),
    'ManagerDashboardScreen': () => const ManagerDashboardScreen(),
    'PosScreen': () => const PosScreen(),
    'UsahaScreen': () => const UsahaScreen(),
    'ProdukScreen': () => const ProdukScreen(),
    'GudangScreen': () => const GudangScreen(),
    'PermintaanStokScreen': () => const PermintaanStokScreen(),
    'TransaksiScreen': () => const TransaksiScreen(),
    'LaporanScreen': () => const LaporanScreen(),
    'AiHubScreen': () => const AiHubScreen(),
    'PortofolioScreen': () => const PortofolioScreen(),
    'ForecastScreen': () => const ForecastScreen(),
    'ChatAiScreen': () => const ChatAiScreen(),
    'UserManagementScreen': () => const UserManagementScreen(),
    'NotifikasiScreen': () => const NotifikasiScreen(),
  };

  for (final vp in viewports.entries) {
    group('Viewport ${vp.key}', () {
      for (final entry in screens.entries) {
        testWidgets('${entry.key} renders with zero overflow at ${vp.key}', (tester) async {
          tester.view.physicalSize = vp.value;
          tester.view.devicePixelRatio = 1.0;
          addTearDown(tester.view.reset);

          final app = await _buildAppProviders(entry.value());
          await tester.pumpWidget(app);
          await tester.pump(const Duration(milliseconds: 150));
          final err = tester.takeException();
          await tester.pumpWidget(const SizedBox.shrink());
          final details = err is FlutterError ? err.toStringDeep() : '$err';
          expect(
            err,
            isNull,
            reason: '${entry.key} threw layout/overflow exception at ${vp.key}:\n$details',
          );
        });
      }
    });
  }

  testWidgets('QrisPaymentDialog renders without overflow on 360x800 Android', (tester) async {
    tester.view.physicalSize = const Size(360, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);

    await tester.pumpWidget(
      MaterialApp(
        theme: AppTheme.lightTheme,
        home: Scaffold(
          body: QrisPaymentDialog(
            unitName: 'Kedai Kopi Nusantara Cabang Utama',
            initialSession: QrisPaymentSession(
              paymentCode: 'QR-360-TEST',
              unitId: 1,
              baseAmount: 145000,
              uniqueCode: 37,
              totalAmount: 145037,
              qrisPayload: '00020101021254061450375802ID6304ABCD',
              status: 'pending',
              autoVerifyEnabled: true,
              mockMode: false,
              expiresAt: '2026-12-06T12:00:00Z',
              remainingSeconds: 299,
            ),
            onPollStatus: (_) async => null,
            onConfirmManual: (_) async => null,
            onCancel: (_) async => true,
            onPaymentCompleted: (_) {},
          ),
        ),
      ),
    );
    await tester.pump(const Duration(milliseconds: 100));
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
