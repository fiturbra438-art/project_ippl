import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';
import 'package:frontend_multi_usaha/models/laporan.dart';
import 'package:frontend_multi_usaha/models/produk.dart';
import 'package:frontend_multi_usaha/models/qris_models.dart';
import 'package:frontend_multi_usaha/providers/auth_provider.dart';
import 'package:frontend_multi_usaha/providers/pos_provider.dart';
import 'package:frontend_multi_usaha/services/csv_import_service.dart';
import 'package:frontend_multi_usaha/services/laporan_csv.dart';
import 'package:frontend_multi_usaha/services/struk_service.dart';
import 'package:frontend_multi_usaha/services/token_storage.dart';
import 'package:frontend_multi_usaha/widgets/qris_payment_dialog.dart';
import 'package:frontend_multi_usaha/widgets/qris_quick_charge_dialog.dart';

class _MemoryTokenStore implements TokenStore {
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

void main() {
  test('buildLaporanCsv escapes formula injection prefixes while keeping negative numbers', () {
    final summary = LaporanSummary(
      totalPemasukan: 100000,
      totalPengeluaran: 150000,
      omzetKotor: 100000,
      diskon: 0,
      refund: 0,
      omzetBersih: 100000,
      hpp: 50000,
      labaOperasional: -50000,
      marginLabaPersen: -50,
      rincianPengeluaran: [
        KategoriPengeluaran(nama: '=CMD("calc")', nominal: 150000, persen: 100),
      ],
      performaUnit: [
        PerformaUnitLaporan(
          namaUnit: '@SUM(A1:A9)',
          pendapatan: 100000,
          pengeluaran: 150000,
          labaBersih: -50000,
          kontribusiPersen: 100,
        ),
      ],
    );

    final csv = buildLaporanCsv(summary, periode: '+2026-01', unit: '-Cabang');
    expect(csv, contains("'+2026-01"));
    expect(csv, contains("'-Cabang"));
    expect(csv, contains("'=CMD(\"\"calc\"\")"));
    expect(csv, contains("'@SUM(A1:A9)"));
    // Nilai numerik negatif tetap valid sebagai angka
    expect(csv, contains('Laba Operasional,-50000.0'));
  });

  test('parseProdukCsv strips UTF-8 BOM and rejects non-numeric min_stok', () {
    const csvWithBom =
        '\uFEFFSKU,Nama,Harga Beli,Harga Jual,Stok,Min Stok\n'
        'SKU-01,Kopi Susu,10000,18000,25,5\n'
        'SKU-02,Teh Tarik,8000,15000,10,abc\n';

    final result = parseProdukCsv(csvWithBom);
    expect(result.rows.length, 1);
    expect(result.rows.first.sku, 'SKU-01');
    expect(result.rows.first.minStok, 5);
    expect(result.errors.length, 1);
    expect(result.errors.first.baris, 3);
    expect(result.errors.first.pesan, contains('min stok tidak valid'));
  });

  test('restoreSession preserves stored token on transient 503 server error', () async {
    final store = _MemoryTokenStore()..value = 'token-valid';
    TokenStorage.store = store;

    final provider = AuthProvider(
      get: (_) async => {
        'status': 'error',
        'statusCode': 503,
        'message': 'Service Unavailable',
      },
    );
    await provider.restoreSession();

    expect(provider.isRestoring, false);
    expect(provider.isAuthenticated, false);
    expect(store.cleared, false);
    expect(store.value, 'token-valid');
  });

  testWidgets('QrisPaymentDialog displays cancelled state without QR code', (tester) async {
    const session = QrisPaymentSession(
      paymentCode: 'QR-CANCEL-1',
      unitId: 1,
      baseAmount: 50000,
      uniqueCode: 12,
      totalAmount: 50012,
      qrisPayload: '000201010212',
      status: 'cancelled',
      autoVerifyEnabled: true,
      mockMode: false,
      expiresAt: '2026-12-05T06:00:00Z',
      remainingSeconds: 0,
    );

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: QrisPaymentDialog(
            initialSession: session,
            unitName: 'Kafe Utama',
            onPollStatus: (_) async => session,
            onCancel: (_) async => true,
            onConfirmManual: (_) async => null,
            onPaymentCompleted: (_) {},
          ),
        ),
      ),
    );

    expect(find.text('Tagihan QRIS Dibatalkan'), findsAtLeastNWidgets(1));
    expect(find.text('Tutup'), findsOneWidget);
    expect(find.text('Konfirmasi Manual'), findsNothing);
  });

  testWidgets('QrisQuickChargeDialog submits exact nominal and shows clean QRIS dialog', (tester) async {
    double? capturedNominal;
    bool? capturedUseUnique;

    await tester.pumpWidget(
      ChangeNotifierProvider<PosProvider>(
        create: (_) => PosProvider(),
        child: MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (ctx) => ElevatedButton(
                onPressed: () {
                  showDialog<void>(
                    context: ctx,
                    builder: (_) => QrisQuickChargeDialog(
                      unitId: 5,
                      unitName: 'Kedai Kopi',
                      onCreatePayment: ({
                        required int unitId,
                        required double nominal,
                        String? keterangan,
                        String? customerName,
                        bool useUniqueCode = false,
                      }) async {
                        capturedNominal = nominal;
                        capturedUseUnique = useUniqueCode;
                        return QrisPaymentSession(
                          paymentCode: 'QR-EXACT-1',
                          unitId: unitId,
                          baseAmount: nominal,
                          uniqueCode: 0,
                          totalAmount: nominal,
                          qrisPayload: '0002010102125405500005802ID6304ABCD',
                          status: 'expired',
                          autoVerifyEnabled: true,
                          mockMode: false,
                          expiresAt: '2026-12-05T06:00:00Z',
                          remainingSeconds: 0,
                        );
                      },
                    ),
                  );
                },
                child: const Text('Buka Tagih'),
              ),
            ),
          ),
        ),
      ),
    );

    await tester.tap(find.text('Buka Tagih'));
    await tester.pumpAndSettle();

    // Tap preset Rp 50.000
    await tester.tap(find.text('Rp 50.000'));
    await tester.pump();
    await tester.tap(find.text('Buat QRIS Tagihan'));
    await tester.pumpAndSettle();

    expect(capturedNominal, 50000.0);
    expect(capturedUseUnique, false);
    expect(find.text('Nominal Tagihan QRIS'), findsOneWidget);
    expect(find.text('Kode Unik QRIS'), findsNothing);
  });

  test('StrukService normalizes Indonesian WA numbers and builds wa.me URI', () {
    expect(StrukService.normalizeWaPhone('0812-3456-789'), '628123456789');
    expect(StrukService.normalizeWaPhone('+62 813 9999 0000'), '6281399990000');
    expect(StrukService.normalizeWaPhone('81234567890'), '6281234567890');
    expect(StrukService.normalizeWaPhone('123'), isNull);
    expect(StrukService.normalizeWaPhone(''), isNull);

    final withPhone = StrukService.buildWhatsAppUri(
      rawPhone: '08123456789',
      text: 'Struk #1',
    );
    expect(withPhone.host, 'wa.me');
    expect(withPhone.path, '/628123456789');
    expect(withPhone.queryParameters['text'], 'Struk #1');

    final withoutPhone = StrukService.buildWhatsAppUri(
      rawPhone: null,
      text: 'Struk #2',
    );
    expect(withoutPhone.host, 'wa.me');
    expect(withoutPhone.path, '/');
    expect(withoutPhone.queryParameters['text'], 'Struk #2');
  });

  test('ProdukModel differentiates barang, jasa, and rental stock alerts', () {
    final jasa = ProdukModel(
      id: 101,
      unitId: 1,
      nama: 'Cuci Sepatu',
      sku: 'JSA-01',
      hargaBeli: 0,
      hargaJual: 35000,
      stok: 0,
      minStok: 0,
      tipe: 'jasa',
      satuan: 'layanan',
    );
    expect(jasa.isJasa, true);
    expect(jasa.isBarang, false);
    expect(jasa.isRental, false);
    expect(jasa.isStokKritis, false);

    final rental = ProdukModel(
      id: 102,
      unitId: 1,
      nama: 'PS5',
      sku: 'RNT-01',
      hargaBeli: 0,
      hargaJual: 20000,
      stok: 1,
      minStok: 1,
      tipe: 'rental',
      satuan: 'jam',
    );
    expect(rental.isRental, true);
    expect(rental.isStokKritis, true);
  });
}
