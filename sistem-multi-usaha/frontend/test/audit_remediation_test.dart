import 'package:flutter_test/flutter_test.dart';
import 'package:frontend_multi_usaha/main.dart';
import 'package:frontend_multi_usaha/models/user_model.dart';
import 'package:frontend_multi_usaha/providers/auth_provider.dart';
import 'package:frontend_multi_usaha/providers/pos_provider.dart';
import 'package:frontend_multi_usaha/screens/pos_screen.dart';
import 'package:frontend_multi_usaha/services/csv_import_service.dart';

void main() {
  group('Audit Remediation Regression Tests', () {
    test('PosProvider.setDiskon clamps negative, >100, and non-finite inputs', () {
      final pos = PosProvider();
      pos.tambahItemKustom(nama: 'Item Uji', harga: 50000, kuantitas: 1);

      pos.setDiskon(-25.0);
      expect(pos.diskonPersen, 0.0);
      expect(pos.grandTotal, 50000.0);

      pos.setDiskon(150.0);
      expect(pos.diskonPersen, 100.0);
      expect(pos.grandTotal, 0.0);

      pos.setDiskon(double.nan);
      expect(pos.diskonPersen, 0.0);
      expect(pos.grandTotal, 50000.0);

      pos.setDiskon(double.infinity);
      expect(pos.diskonPersen, 0.0);
      expect(pos.grandTotal, 50000.0);

      pos.setDiskon(15.0);
      expect(pos.diskonPersen, 15.0);
      expect(pos.grandTotal, 42500.0);
    });

    test('AuthProvider.cancel2FA resets awaiting state cleanly', () {
      final auth = AuthProvider(
        get: (_) async => {'status': 'error', 'statusCode': 401},
      );
      auth.cancel2FA();
      expect(auth.isAwaiting2FA, isFalse);
      expect(auth.lastError, isNull);
    });

    test('resolveInitialScreenForRole blocks kasir from owner-only routes', () {
      expect(resolveInitialScreenForRole(UserRole.kasir, 'users'), isA<PosScreen>());
      expect(resolveInitialScreenForRole(UserRole.kasir, 'ai_hub'), isA<PosScreen>());
      expect(resolveInitialScreenForRole(UserRole.kasir, 'portofolio'), isA<PosScreen>());
    });

    test('parseProdukCsv detects case-insensitive duplicate SKUs and handles BOM', () {
      const csv = '\uFEFFSKU,Nama,Harga Beli,Harga Jual,Stok,Min Stok\n'
          'KOP-01,"Kopi, Arabika",15.000,"25,000.50",10,3\n'
          'kop-01,Kopi Duplikat,10000,20000,5,2\n';

      final parsed = parseProdukCsv(csv);
      expect(parsed.rows.length, 1);
      expect(parsed.rows.first.hargaBeli, 15000.0);
      expect(parsed.rows.first.hargaJual, 25000.5);
      expect(parsed.errors.length, 1);
      expect(parsed.errors.first.baris, 3);
      expect(parsed.errors.first.pesan, contains('SKU duplikat'));
    });
  });
}
