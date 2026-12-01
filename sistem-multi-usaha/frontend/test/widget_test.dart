import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';
import 'package:frontend_multi_usaha/main.dart';
import 'package:frontend_multi_usaha/providers/auth_provider.dart';
import 'package:frontend_multi_usaha/services/token_storage.dart';
import 'package:frontend_multi_usaha/providers/pos_provider.dart';
import 'package:frontend_multi_usaha/providers/produk_provider.dart';
import 'package:frontend_multi_usaha/providers/gudang_provider.dart';
import 'package:frontend_multi_usaha/providers/transaksi_provider.dart';
import 'package:frontend_multi_usaha/providers/laporan_provider.dart';
import 'package:frontend_multi_usaha/providers/permintaan_stok_provider.dart';
import 'package:frontend_multi_usaha/providers/notifikasi_provider.dart';

class _EmptyStore implements TokenStore {
  @override
  Future<String?> read() async => null;

  @override
  Future<void> write(String token) async {}

  @override
  Future<void> clear() async {}
}

void main() {
  testWidgets('App smoke test renders login screen with MultiProvider',
      (WidgetTester tester) async {
    TokenStorage.store = _EmptyStore();
    await tester.pumpWidget(
      MultiProvider(
        providers: [
          ChangeNotifierProvider(
              create: (_) => AuthProvider()..restoreSession()),
          ChangeNotifierProvider(create: (_) => PosProvider()),
          ChangeNotifierProvider(create: (_) => ProdukProvider()),
          ChangeNotifierProvider(create: (_) => GudangProvider()),
          ChangeNotifierProvider(create: (_) => TransaksiProvider()),
          ChangeNotifierProvider(create: (_) => LaporanProvider()),
          ChangeNotifierProvider(create: (_) => PermintaanStokProvider()),
          ChangeNotifierProvider(create: (_) => NotifikasiProvider()),
        ],
        child: const MultiUsahaApp(),
      ),
    );

    await tester.pumpAndSettle();
    expect(find.textContaining('MultiUsaha'), findsWidgets);
  });
}
