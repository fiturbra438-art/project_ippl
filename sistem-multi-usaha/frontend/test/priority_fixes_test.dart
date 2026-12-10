import 'package:flutter_test/flutter_test.dart';
import 'package:frontend_multi_usaha/providers/laporan_provider.dart';
import 'package:frontend_multi_usaha/providers/notifikasi_provider.dart';

void main() {
  test('NotifikasiProvider gives distinct IDs and read state per unit for same product', () async {
    final provider = NotifikasiProvider(
      apiGet: (endpoint) async {
        if (endpoint == '/gudang/permintaan') {
          return {'status': 'success', 'data': []};
        }
        if (endpoint == '/produk/low-stock') {
          return {
            'status': 'success',
            'data': [
              {'id': 12, 'unit_id': 1, 'nama': 'Kopi Arabika', 'stok': 2, 'min_stok': 5, 'tipe': 'barang'},
              {'id': 12, 'unit_id': 2, 'nama': 'Kopi Arabika', 'stok': 1, 'min_stok': 5, 'tipe': 'barang'},
            ],
          };
        }
        return null;
      },
    );

    await provider.fetchNotifikasiFromApi();
    expect(provider.daftarNotifikasi.length, 2);
    final n1 = provider.daftarNotifikasi[0];
    final n2 = provider.daftarNotifikasi[1];
    expect(n1.id, isNot(equals(n2.id)));
    expect(provider.unreadCount, 2);

    provider.tandaiDibaca(n1.id);
    expect(provider.unreadCount, 1);

    // Refresh dari API mempertahankan status dibaca secara independen per unit
    await provider.fetchNotifikasiFromApi();
    expect(provider.daftarNotifikasi[0].isDibaca, isTrue);
    expect(provider.daftarNotifikasi[1].isDibaca, isFalse);
    expect(provider.unreadCount, 1);
  });

  test('LaporanProvider parses rincian_pengeluaran_per_kategori and performa_unit', () async {
    final provider = LaporanProvider(
      apiGet: (_) async => {
        'status': 'success',
        'data': {
          'total_pemasukan': 500000.0,
          'total_pengeluaran': 100000.0,
          'omzet_kotor': 520000.0,
          'diskon': 20000.0,
          'refund': 0.0,
          'omzet_bersih': 500000.0,
          'hpp': 200000.0,
          'rincian_pengeluaran_per_kategori': [
            {'kategori': 'Listrik', 'total': 40000.0},
            {'kategori': 'Gaji', 'total': 60000.0},
          ],
          'performa_unit': [
            {
              'unit_id': 1,
              'nama_unit': 'Cabang A',
              'pemasukan': 350000.0,
              'pengeluaran': 60000.0,
              'laba_bersih': 290000.0,
              'kontribusi_persen': 70.0,
            },
            {
              'unit_id': 2,
              'nama_unit': 'Cabang B',
              'pemasukan': 150000.0,
              'pengeluaran': 40000.0,
              'laba_bersih': 110000.0,
              'kontribusi_persen': 30.0,
            },
          ],
        },
      },
    );

    await provider.fetchLaporanFromApi();
    expect(provider.lastError, isNull);
    expect(provider.summary.rincianPengeluaran.length, 2);
    expect(provider.summary.rincianPengeluaran.first.nama, 'Gaji');
    expect(provider.summary.rincianPengeluaran.first.persen, 60.0);
    expect(provider.summary.rincianPengeluaran.last.nama, 'Listrik');
    expect(provider.summary.rincianPengeluaran.last.persen, 40.0);
    expect(provider.summary.performaUnit.length, 2);
    expect(provider.summary.performaUnit.first.namaUnit, 'Cabang A');
    expect(provider.summary.performaUnit.first.kontribusiPersen, 70.0);
  });
}
