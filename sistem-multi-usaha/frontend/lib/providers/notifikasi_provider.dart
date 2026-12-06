import 'package:flutter/material.dart';
import '../models/notifikasi_model.dart';
import '../services/api_service.dart';

class NotifikasiProvider extends ChangeNotifier {
  final List<NotifikasiItem> _daftarNotifikasi = [];
  final Set<String> _dibacaKeys = {};
  bool _isLoading = false;

  List<NotifikasiItem> get daftarNotifikasi => _daftarNotifikasi;
  bool get isLoading => _isLoading;
  int get unreadCount => _daftarNotifikasi.where((n) => !n.isDibaca).length;

  Future<void> fetchNotifikasiFromApi() async {
    _isLoading = true;
    notifyListeners();

    final items = <NotifikasiItem>[];

    try {
      // 1. Permintaan Tambah Stok yang masih menunggu persetujuan (pending)
      final reqRes = await ApiService.get('/gudang/permintaan');
      if (reqRes != null && reqRes['status'] == 'success' && reqRes['data'] is List) {
        for (final raw in reqRes['data'] as List) {
          final m = Map<String, dynamic>.from(raw as Map);
          final status = (m['status'] as String? ?? 'pending').toLowerCase();
          if (status != 'pending') continue;
          final id = (m['id'] as num?)?.toInt() ?? 0;
          final key = 'req_$id';
          final produk = m['nama_produk'] as String? ?? 'Produk';
          final qty = (m['jumlah_diminta'] as num?)?.toInt() ?? 0;
          final unit = m['nama_unit'] as String? ?? 'Unit Usaha';
          final pemohon = m['pemohon'] as String? ?? 'Staf';
          final alasan = (m['alasan'] as String? ?? '').trim();
          final waktu = DateTime.tryParse(m['waktu_pengajuan'] as String? ?? '') ?? DateTime.now();

          items.add(
            NotifikasiItem(
              id: 100000 + id,
              judul: 'Permintaan Restok: $produk (+$qty)',
              pesan: 'Diajukan oleh $pemohon untuk unit $unit'
                  '${alasan.isNotEmpty ? ' — "$alasan"' : ''}. Ketuk untuk tinjau & setujui.',
              jenis: JenisNotifikasi.permintaanStok,
              waktu: waktu,
              isDibaca: _dibacaKeys.contains(key),
            ),
          );
        }
      }
    } catch (e) {
      debugPrint('NotifikasiProvider permintaan fetch error: $e');
    }

    try {
      // 2. Peringatan Stok Kritis (tidak termasuk item jasa)
      final lowRes = await ApiService.get('/produk/low-stock');
      if (lowRes != null && lowRes['status'] == 'success' && lowRes['data'] is List) {
        for (final raw in lowRes['data'] as List) {
          final m = Map<String, dynamic>.from(raw as Map);
          final tipe = (m['tipe'] as String? ?? 'barang').toLowerCase();
          if (tipe == 'jasa') continue;
          final id = (m['id'] as num?)?.toInt() ?? 0;
          final key = 'low_$id';
          final nama = m['nama'] as String? ?? 'Produk';
          final stok = (m['stok'] as num?)?.toInt() ?? 0;
          final minStok = (m['min_stok'] as num?)?.toInt() ?? 0;

          items.add(
            NotifikasiItem(
              id: 200000 + id,
              judul: 'Stok Menipis: $nama',
              pesan: 'Sisa stok saat ini $stok (batas minimum $minStok). Pertimbangkan restok segera.',
              jenis: JenisNotifikasi.stokMenipis,
              waktu: DateTime.now(),
              isDibaca: _dibacaKeys.contains(key),
            ),
          );
        }
      }
    } catch (e) {
      debugPrint('NotifikasiProvider low-stock fetch error: $e');
    }

    _daftarNotifikasi
      ..clear()
      ..addAll(items);
    _isLoading = false;
    notifyListeners();
  }

  void tandaiDibaca(int id) {
    final idx = _daftarNotifikasi.indexWhere((n) => n.id == id);
    if (idx != -1) {
      _daftarNotifikasi[idx].isDibaca = true;
      final prefix = id >= 200000 ? 'low_${id - 200000}' : 'req_${id - 100000}';
      _dibacaKeys.add(prefix);
      notifyListeners();
    }
  }

  void tandaiSemuaDibaca() {
    for (final n in _daftarNotifikasi) {
      n.isDibaca = true;
      final prefix = n.id >= 200000 ? 'low_${n.id - 200000}' : 'req_${n.id - 100000}';
      _dibacaKeys.add(prefix);
    }
    notifyListeners();
  }
}
