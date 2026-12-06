import 'package:flutter/material.dart';
import '../models/permintaan_stok_model.dart';
import '../services/api_service.dart';

class PermintaanStokProvider extends ChangeNotifier {
  // Data permintaan stok yang disinkronkan langsung dari PostgreSQL backend
  List<PermintaanStokModel> _daftarPermintaan = [];
  bool _isLoading = false;
  String? _lastError;
  String? _lastMessage;

  List<PermintaanStokModel> get daftarPermintaan => _daftarPermintaan;
  int get pendingCount => _daftarPermintaan.where((p) => p.status == StatusPermintaanStok.pending).length;
  bool get isLoading => _isLoading;
  String? get lastError => _lastError;
  String? get lastMessage => _lastMessage;

  PermintaanStokModel _parseItem(Map<String, dynamic> item) {
    final stStr = (item['status'] as String? ?? 'pending').toLowerCase();
    StatusPermintaanStok stEnum = StatusPermintaanStok.pending;
    if (stStr == 'disetujui') stEnum = StatusPermintaanStok.disetujui;
    if (stStr == 'ditolak') stEnum = StatusPermintaanStok.ditolak;
    if (stStr == 'selesai') stEnum = StatusPermintaanStok.selesai;

    return PermintaanStokModel(
      id: (item['id'] as num).toInt(),
      unitId: (item['unit_id'] as num).toInt(),
      productId: (item['product_id'] as num?)?.toInt(),
      namaUnit: item['nama_unit'] as String? ?? 'Unit Usaha',
      pemohon: item['pemohon'] as String? ?? 'Admin',
      namaProduk: item['nama_produk'] as String? ?? '',
      jumlahDiminta: (item['jumlah_diminta'] as num?)?.toInt() ?? 1,
      alasan: item['alasan'] as String? ?? '',
      waktuPengajuan: DateTime.tryParse(item['waktu_pengajuan'] as String? ?? '') ?? DateTime.now(),
      status: stEnum,
      diprosesOleh: item['diproses_oleh'] as String?,
      waktuDiproses: DateTime.tryParse(item['waktu_diproses'] as String? ?? ''),
    );
  }

  Future<void> fetchPermintaanFromApi({int? unitId}) async {
    _isLoading = true;
    _lastError = null;
    notifyListeners();
    try {
      final endpoint = (unitId != null && unitId > 0) ? '/gudang/permintaan?unit_id=$unitId' : '/gudang/permintaan';
      final res = await ApiService.get(endpoint);
      if (res != null && res['status'] == 'success' && res['data'] != null) {
        final list = res['data'] as List;
        _daftarPermintaan = list
            .map<PermintaanStokModel>((item) => _parseItem(Map<String, dynamic>.from(item as Map)))
            .toList();
      } else if (res != null && res['status'] == 'error') {
        _lastError = res['message'] as String?;
      }
    } catch (e) {
      debugPrint('PermintaanStokProvider.fetchPermintaanFromApi error: $e');
      _lastError = 'Gagal memuat permintaan stok: $e';
    }
    _isLoading = false;
    notifyListeners();
  }

  Future<bool> ajukanPermintaan(PermintaanStokModel permintaan) async {
    _lastError = null;
    _lastMessage = null;
    try {
      final res = await ApiService.post('/gudang/permintaan', {
        'unit_id': permintaan.unitId,
        if (permintaan.productId != null && permintaan.productId! > 0)
          'product_id': permintaan.productId,
        'nama_produk': permintaan.namaProduk,
        'jumlah_diminta': permintaan.jumlahDiminta,
        'alasan': permintaan.alasan,
      });
      if (res != null && res['status'] == 'success') {
        _lastMessage = res['message'] as String?;
        await fetchPermintaanFromApi();
        return true;
      }
      _lastError = res?['message'] as String? ?? 'Gagal mengajukan permintaan stok.';
    } catch (e) {
      debugPrint('PermintaanStokProvider.ajukanPermintaan error: $e');
      _lastError = 'Gagal mengajukan permintaan stok: $e';
    }

    notifyListeners();
    return false;
  }

  Future<bool> setujuiPermintaan(int id) async {
    _lastError = null;
    _lastMessage = null;
    try {
      final res = await ApiService.patch('/gudang/permintaan/$id/status', {
        'status': 'disetujui',
      });
      if (res != null && res['status'] == 'success') {
        _lastMessage = res['message'] as String?;
        final idx = _daftarPermintaan.indexWhere((p) => p.id == id);
        if (idx != -1) {
          if (res['data'] is Map) {
            _daftarPermintaan[idx] = _parseItem(Map<String, dynamic>.from(res['data'] as Map));
          } else {
            _daftarPermintaan[idx].status = StatusPermintaanStok.disetujui;
          }
          notifyListeners();
        }
        return true;
      }
      _lastError = res?['message'] as String? ?? 'Gagal menyetujui permintaan stok.';
    } catch (e) {
      debugPrint('PermintaanStokProvider.setujuiPermintaan error: $e');
      _lastError = 'Gagal menyetujui permintaan stok: $e';
    }

    notifyListeners();
    return false;
  }

  Future<bool> tolakPermintaan(int id) async {
    _lastError = null;
    _lastMessage = null;
    try {
      final res = await ApiService.patch('/gudang/permintaan/$id/status', {
        'status': 'ditolak',
      });
      if (res != null && res['status'] == 'success') {
        _lastMessage = res['message'] as String?;
        final idx = _daftarPermintaan.indexWhere((p) => p.id == id);
        if (idx != -1) {
          if (res['data'] is Map) {
            _daftarPermintaan[idx] = _parseItem(Map<String, dynamic>.from(res['data'] as Map));
          } else {
            _daftarPermintaan[idx].status = StatusPermintaanStok.ditolak;
          }
          notifyListeners();
        }
        return true;
      }
      _lastError = res?['message'] as String? ?? 'Gagal menolak permintaan stok.';
    } catch (e) {
      debugPrint('PermintaanStokProvider.tolakPermintaan error: $e');
      _lastError = 'Gagal menolak permintaan stok: $e';
    }

    notifyListeners();
    return false;
  }
}
