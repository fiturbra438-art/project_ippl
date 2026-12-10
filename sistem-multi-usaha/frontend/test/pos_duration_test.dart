import 'package:flutter_test/flutter_test.dart';
import 'package:frontend_multi_usaha/models/produk.dart';
import 'package:frontend_multi_usaha/providers/pos_provider.dart';
import 'package:frontend_multi_usaha/services/struk_service.dart';

void main() {
  group('Rental & Jasa duration separation from quantity', () {
    test('Rental separates unit quantity from duration (days/hours)', () {
      final pos = PosProvider();
      final kamera = ProdukModel(
        id: 101,
        unitId: 1,
        nama: 'Kamera Sony Alpha',
        sku: 'RNT-001',
        hargaBeli: 0,
        hargaJual: 150000,
        stok: 5,
        minStok: 1,
        tipe: 'rental',
        satuan: 'hari',
      );

      pos.tambahKeKeranjang(kamera, tipe: ItemType.rental, durasi: 1, unitDurasi: 'hari');
      final item = pos.keranjang.first;

      // Tambah jumlah unit menjadi 2 (durasi tetap 1 hari)
      pos.ubahKuantitasById(item.id, 1);
      expect(item.kuantitas, 2);
      expect(item.durasiSewa, 1);
      expect(item.subtotal, 300000);

      // Tambah lama sewa menjadi 3 hari (jumlah unit tetap 2)
      pos.ubahDurasiById(item.id, 2);
      expect(item.kuantitas, 2);
      expect(item.durasiSewa, 3);
      expect(item.unitDurasi, 'hari');
      expect(item.hargaEfektif, 450000);
      expect(item.subtotal, 900000);
    });

    test('Jasa separates service quantity from service duration (days/hours)', () {
      final pos = PosProvider();
      final jasa = ProdukModel(
        id: 202,
        unitId: 1,
        nama: 'Jasa Teknisi Lapangan',
        sku: 'JSA-001',
        hargaBeli: 0,
        hargaJual: 100000,
        stok: 0,
        minStok: 0,
        tipe: 'jasa',
        satuan: 'hari',
      );

      pos.tambahKeKeranjang(jasa, tipe: ItemType.jasa, durasi: 1, unitDurasi: 'hari');
      final item = pos.keranjang.first;

      // Default 1 jasa x 1 hari = 100.000
      expect(item.subtotal, 100000);

      // 2 jasa x 3 hari = 600.000
      pos.ubahKuantitasById(item.id, 1);
      pos.ubahDurasiById(item.id, 2);
      expect(item.kuantitas, 2);
      expect(item.durasiSewa, 3);
      expect(item.hargaEfektif, 300000);
      expect(item.subtotal, 600000);

      // Ganti satuan durasi ke minggu tidak mengubah kuantitas
      pos.setUnitDurasiById(item.id, 'minggu');
      expect(item.kuantitas, 2);
      expect(item.unitDurasi, 'minggu');
    });

    test('Barang ignores duration edits and only uses quantity', () {
      final pos = PosProvider();
      final kopi = ProdukModel(
        id: 303,
        unitId: 1,
        nama: 'Kopi Arabika',
        sku: 'RET-001',
        hargaBeli: 25000,
        hargaJual: 45000,
        stok: 20,
        minStok: 5,
        tipe: 'barang',
        satuan: 'pcs',
      );

      pos.tambahKeKeranjang(kopi, tipe: ItemType.barang);
      final item = pos.keranjang.first;
      pos.ubahDurasiById(item.id, 5);
      expect(item.supportsDuration, false);
      expect(item.durasiSewa, 1);
      expect(item.subtotal, 45000);
    });

    test('StrukService displays quantity and duration separately for rental and jasa', () {
      final items = [
        CartItem(
          id: 'r1',
          nama: 'Kamera Sony',
          harga: 150000,
          kuantitas: 2,
          tipe: ItemType.rental,
          durasiSewa: 3,
          unitDurasi: 'hari',
        ),
        CartItem(
          id: 'j1',
          nama: 'Jasa Dokumentasi',
          harga: 200000,
          kuantitas: 1,
          tipe: ItemType.jasa,
          durasiSewa: 2,
          unitDurasi: 'hari',
        ),
      ];

      final struk = StrukService.formatStrukPos(
        unitNama: 'Studio Multi',
        items: items,
        subtotal: 1300000,
        diskonPersen: 0,
        nominalDiskon: 0,
        total: 1300000,
        metodeBayar: 'Tunai',
      );

      expect(struk, contains('2x × 3 hari'));
      expect(struk, contains('1x × 2 hari'));
    });
  });
}
