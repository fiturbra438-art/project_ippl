import 'package:flutter_test/flutter_test.dart';
import 'package:frontend_multi_usaha/services/csv_import_service.dart';

void main() {
  test('parses valid CSV with header and quoted name', () {
    const csv = 'SKU,Nama,Harga Beli,Harga Jual,Stok\n'
        'A1,"Kopi, Arabika",10000,15000,20\n'
        'B2,Teh,5000,8000,10,3\n';
    final result = parseProdukCsv(csv);
    expect(result.errors, isEmpty);
    expect(result.rows.length, 2);
    expect(result.rows.first.nama, 'Kopi, Arabika');
    expect(result.rows.last.minStok, 3);
  });

  test('rejects malformed and duplicate rows', () {
    const csv = 'SKU,Nama,Harga Beli,Harga Jual,Stok\n'
        'A1,Kopi,10000,15000,20\n'
        'A1,Kopi Dua,10000,15000,5\n'
        'B2,Teh,-1,8000,10\n'
        'C3,Susu,1000,2000\n';
    final result = parseProdukCsv(csv);
    expect(result.rows.length, 1);
    expect(result.errors.length, 3);
  });

  test('parses indonesian thousand separators', () {
    const csv = 'A1,Kopi,10.000,15.000,5\n';
    final result = parseProdukCsv(csv);
    expect(result.errors, isEmpty);
    expect(result.rows.single.hargaBeli, 10000);
    expect(result.rows.single.hargaJual, 15000);
  });

  test('parses english comma thousand separators and decimals accurately', () {
    const csv = 'SKU,Nama,Harga Beli,Harga Jual,Stok\n'
        'E1,Kopi English,"15,000","25,000.50",8\n'
        'E2,Gula Besar,"1,250,000","1.500.000,50",3\n'
        'E3,Teh Desimal,"12,50","15000,75",4\n';
    final result = parseProdukCsv(csv);
    expect(result.errors, isEmpty);
    expect(result.rows.length, 3);
    expect(result.rows[0].hargaBeli, 15000.0);
    expect(result.rows[0].hargaJual, 25000.5);
    expect(result.rows[1].hargaBeli, 1250000.0);
    expect(result.rows[1].hargaJual, 1500000.5);
    expect(result.rows[2].hargaBeli, 12.5);
    expect(result.rows[2].hargaJual, 15000.75);
  });
}
