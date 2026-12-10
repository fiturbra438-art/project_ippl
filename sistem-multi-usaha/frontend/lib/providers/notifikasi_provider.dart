import 'package:flutter/material.dart';
import '../models/notifikasi_model.dart';
import '../services/api_service.dart';

typedef NotifikasiApiGet = Future<Map<String, dynamic>?> Function(String endpoint);

class NotifikasiProvider extends ChangeNotifier {
  NotifikasiProvider({NotifikasiApiGet? apiGet})
      : _apiGet = apiGet ?? ApiService.get;

  final NotifikasiApiGet _apiGet;
  final List<NotifikasiItem> _daftarNotifikasi = [];
  final Set<String> _dibacaKeys = {};
  final Map<int, String> _idToKey = {};
  bool _isLoading = false;

  List<NotifikasiItem> get daftarNotifikasi => _daftarNotifikasi;
  bool get isLoading => _isLoading;
  int get unreadCount => _daftarNotifikasi.where((n) => !n.isDibaca).length;

  Future<void> fetchNotifikasiFromApi() async {
    _isLoading = true;
    notifyListeners();

    final items = <NotifikasiItem>[];
    final nextIdToKey = <int, String>{};

    try {
      // 1. Permintaan Tambah Stok yang masih menunggu persetujuan (pending)
      final reqRes = await _apiGet('/gudang/permintaan');
      if (reqRes != null && reqRes['status'] == 'success' && reqRes['data'] is List) {
        for (final raw in reqRes['data'] as List) {
          final m = Map<String, dynamic>.from(raw as Map);
          final status = (m['status'] as String? ?? 'pending').toLowerCase();
          if (status != 'pending') continue;
          final id = (m['id'] as num?)?.toInt() ?? 0;
          final notifId = 100000 + id;
          final key = 'req_$id';
          final produk = m['nama_produk'] as String? ?? 'Produk';
          final qty = (m['jumlah_diminta'] as num?)?.toInt() ?? 0;
          final unit = m['nama_unit'] as String? ?? 'Unit Usaha';
          final pemohon = m['pemohon'] as String? ?? 'Staf';
          final alasan = (m['alasan'] as String? ?? '').trim();
          final waktu = DateTime.tryParse(m['waktu_pengajuan'] as String? ?? '') ?? DateTime.now();

          nextIdToKey[notifId] = key;
          items.add(
            NotifikasiItem(
              id: notifId,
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
      final lowRes = await _apiGet('/produk/low-stock');
      if (lowRes != null && lowRes['status'] == 'success' && lowRes['data'] is List) {
        for (final raw in lowRes['data'] as List) {
          final m = Map<String, dynamic>.from(raw as Map);
          final tipe = (m['tipe'] as String? ?? 'barang').toLowerCase();
          if (tipe == 'jasa') continue;
          final id = (m['id'] as num?)?.toInt() ?? 0;
          final unitId = (m['unit_id'] as num?)?.toInt() ?? 0;
          final notifId = 200000000 + (unitId * 100000) + id;
          final key = 'low_${unitId}_$id';
          final nama = m['nama'] as String? ?? 'Produk';
          final stok = (m['stok'] as num?)?.toInt() ?? 0;
          final minStok = (m['min_stok'] as num?)?.toInt() ?? 0;

          nextIdToKey[notifId] = key;
          items.add(
            NotifikasiItem(
              id: notifId,
              judul: 'Stok Menipis: $nama',
              pesan: 'Unit #$unitId — Sisa stok saat ini $stok (batas minimum $minStok). Pertimbangkan restok segera.',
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

    _idToKey
      ..clear()
      ..addAll(nextIdToKey);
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
      final key = _idToKey[id] ?? (id >= 200000 ? 'low_$id' : 'req_${id - 100000}');
      _dibacaKeys.add(key);
      notifyListeners();
    }
  }

  void tandaiSemuaDibaca() {
    for (final n in _daftarNotifikasi) {
      n.isDibaca = true;
      final key = _idToKey[n.id] ?? (n.id >= 200000 ? 'low_${n.id}' : 'req_${n.id - 100000}');
      _dibacaKeys.add(key);
    }
    notifyListeners();
  }
}
