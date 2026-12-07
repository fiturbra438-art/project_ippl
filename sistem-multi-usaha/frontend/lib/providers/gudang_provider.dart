import 'package:flutter/material.dart';
import '../models/gudang_model.dart';
import '../services/api_service.dart';

class GudangProvider extends ChangeNotifier {
  // Data gudang yang disinkronkan langsung dari PostgreSQL backend
  List<TransferStokModel> _daftarTransfer = [];
  List<StokOpnameModel> _daftarOpname = [];
  List<MutasiStokModel> _daftarMutasi = [];
  List<TransferUnitOption> _daftarUnitMitra = [];
  int? _lastFilterUnitId;
  bool _isLoading = false;
  String? _lastError;

  List<TransferStokModel> get daftarTransfer => _daftarTransfer;
  List<StokOpnameModel> get daftarOpname => _daftarOpname;
  List<MutasiStokModel> get daftarMutasi => _daftarMutasi;
  List<TransferUnitOption> get daftarUnitMitra => _daftarUnitMitra;
  bool get isLoading => _isLoading;
  String? get lastError => _lastError;

  Future<void> fetchTransferUnitsFromApi() async {
    try {
      final res = await ApiService.get('/gudang/units');
      if (res != null && res['status'] == 'success' && res['data'] is List) {
        final list = res['data'] as List;
        _daftarUnitMitra = list.map<TransferUnitOption>((item) {
          return TransferUnitOption(
            id: (item['id'] as num).toInt(),
            nama: item['nama'] as String? ?? '',
            jenisUsaha: item['jenis_usaha'] as String? ?? '',
            lokasi: item['lokasi'] as String? ?? '',
          );
        }).toList();
        notifyListeners();
      }
    } catch (e) {
      debugPrint('GudangProvider.fetchTransferUnitsFromApi error: $e');
    }
  }

  Future<List<UnitTransferProduct>> fetchUnitProductsForTransfer(int unitId) async {
    try {
      final res = await ApiService.get('/gudang/unit-products?unit_id=$unitId');
      if (res != null && res['status'] == 'success' && res['data'] is List) {
        final list = res['data'] as List;
        return list.map<UnitTransferProduct>((item) {
          final stok = (item['stok'] as num?)?.toInt() ?? 0;
          final reserved = (item['reserved_qty'] as num?)?.toInt() ?? 0;
          final tersedia = (item['stok_tersedia'] as num?)?.toInt() ?? (stok - reserved).clamp(0, stok);
          return UnitTransferProduct(
            id: (item['id'] as num).toInt(),
            unitId: (item['unit_id'] as num?)?.toInt() ?? unitId,
            nama: item['nama'] as String? ?? '',
            sku: item['sku'] as String? ?? '',
            stok: stok,
            reservedQty: reserved,
            stokTersedia: tersedia,
            satuan: item['satuan'] as String? ?? 'pcs',
          );
        }).toList();
      }
      if (res != null && res['status'] == 'error') {
        _lastError = res['message'] as String?;
      }
    } catch (e) {
      debugPrint('GudangProvider.fetchUnitProductsForTransfer error: $e');
    }
    return const [];
  }

  Future<void> fetchTransferFromApi({int? unitId}) async {
    _lastFilterUnitId = unitId;
    _isLoading = true;
    _lastError = null;
    notifyListeners();
    try {
      final endpoint = (unitId != null && unitId > 0) ? '/gudang/transfer?unit_id=$unitId' : '/gudang/transfer';
      final res = await ApiService.get(endpoint);
      if (res != null && res['status'] == 'success' && res['data'] != null) {
        final list = res['data'] as List;
        _daftarTransfer = list.map<TransferStokModel>((item) {
          final stStr = (item['status'] as String? ?? 'pending').toLowerCase();
          StatusTransfer stEnum = StatusTransfer.pending;
          if (stStr == 'diterima') stEnum = StatusTransfer.diterima;
          if (stStr == 'ditolak') stEnum = StatusTransfer.ditolak;
          if (stStr == 'disetujui') stEnum = StatusTransfer.disetujui;
          if (stStr == 'dikirim') stEnum = StatusTransfer.dikirim;
          if (stStr == 'dibatalkan') stEnum = StatusTransfer.dibatalkan;

          return TransferStokModel(
            id: (item['id'] as num).toInt(),
            unitAsalId: (item['unit_asal_id'] as num).toInt(),
            namaUnitAsal: item['nama_unit_asal'] as String? ?? '',
            unitTujuanId: (item['unit_tujuan_id'] as num).toInt(),
            namaUnitTujuan: item['nama_unit_tujuan'] as String? ?? '',
            produkId: (item['produk_id'] as num?)?.toInt() ?? 0,
            namaProduk: item['nama_produk'] as String? ?? '',
            jumlah: (item['jumlah'] as num?)?.toInt() ?? 1,
            waktuKirim: DateTime.tryParse(item['waktu_kirim'] as String? ?? '') ?? DateTime.now(),
            waktuTerima: DateTime.tryParse(item['waktu_terima'] as String? ?? ''),
            pemohon: item['pemohon'] as String?,
            disetujuiOleh: item['disetujui_oleh'] as String?,
            dikirimOleh: item['dikirim_oleh'] as String?,
            diterimaOleh: item['diterima_oleh'] as String?,
            alasanPenolakan: item['alasan_penolakan'] as String?,
            dibatalkanOleh: item['dibatalkan_oleh'] as String?,
            status: stEnum,
          );
        }).toList();
      } else if (res != null && res['status'] == 'error') {
        _lastError = res['message'] as String?;
      }
    } catch (e) {
      debugPrint('GudangProvider.fetchTransferFromApi error: $e');
      _lastError = 'Gagal memuat data transfer stok: $e';
    }
    _isLoading = false;
    notifyListeners();
  }

  Future<void> fetchOpnameFromApi({int? unitId}) async {
    _isLoading = true;
    _lastError = null;
    notifyListeners();
    try {
      final endpoint = (unitId != null && unitId > 0) ? '/gudang/opname?unit_id=$unitId' : '/gudang/opname';
      final res = await ApiService.get(endpoint);
      if (res != null && res['status'] == 'success' && res['data'] != null) {
        final list = res['data'] as List;
        _daftarOpname = list.map<StokOpnameModel>((item) {
          return StokOpnameModel(
            id: (item['id'] as num).toInt(),
            unitId: (item['unit_id'] as num).toInt(),
            namaUnit: item['nama_unit'] as String? ?? '',
            productId: ((item['product_id'] ?? item['produk_id']) as num?)?.toInt() ?? 0,
            namaProduk: item['nama_produk'] as String? ?? '',
            stokSistem: (item['stok_sistem'] as num?)?.toInt() ?? 0,
            stokFisik: (item['stok_fisik'] as num?)?.toInt() ?? 0,
            alasan: item['alasan'] as String? ?? '',
            tanggal: DateTime.tryParse(item['tanggal'] as String? ?? '') ?? DateTime.now(),
          );
        }).toList();
      } else if (res != null && res['status'] == 'error') {
        _lastError = res['message'] as String?;
      }
    } catch (e) {
      debugPrint('GudangProvider.fetchOpnameFromApi error: $e');
      _lastError = 'Gagal memuat data stok opname: $e';
    }
    _isLoading = false;
    notifyListeners();
  }

  Future<void> fetchMutasiFromApi({int? unitId}) async {
    try {
      final endpoint = (unitId != null && unitId > 0) ? '/gudang/mutasi?unit_id=$unitId' : '/gudang/mutasi';
      final res = await ApiService.get(endpoint);
      if (res != null && res['status'] == 'success' && res['data'] is List) {
        final list = res['data'] as List;
        _daftarMutasi = list.map<MutasiStokModel>((item) {
          return MutasiStokModel(
            id: (item['id'] as num).toInt(),
            jenis: (item['jenis'] as String? ?? 'MASUK').toUpperCase(),
            namaProduk: item['nama_produk'] as String? ?? '',
            jumlah: (item['jumlah'] as num?)?.toInt() ?? 0,
            sumberTujuan: item['sumber_tujuan'] as String? ?? '',
            tanggal: DateTime.tryParse(item['tanggal'] as String? ?? '') ?? DateTime.now(),
          );
        }).toList();
        notifyListeners();
      }
    } catch (e) {
      debugPrint('GudangProvider.fetchMutasiFromApi error: $e');
    }
  }

  Future<bool> kirimTransferStok(TransferStokModel transfer, {int? activeUnitId}) async {
    _lastError = null;
    try {
      final res = await ApiService.post('/gudang/transfer', {
        'unit_asal_id': transfer.unitAsalId,
        'unit_tujuan_id': transfer.unitTujuanId,
        'produk_id': transfer.produkId,
        'jumlah': transfer.jumlah,
      });
      if (res != null && res['status'] == 'success') {
        await fetchTransferFromApi(unitId: activeUnitId ?? _lastFilterUnitId);
        return true;
      }
      _lastError = res?['message'] as String? ?? 'Gagal mengajukan transfer stok.';
    } catch (e) {
      debugPrint('GudangProvider.kirimTransferStok error: $e');
      _lastError = 'Gagal mengajukan transfer stok: $e';
    }

    notifyListeners();
    return false;
  }

  Future<bool> konfirmasiPenerimaan(int id) async {
    return _ubahStatusTransfer(id, 'diterima');
  }

  Future<bool> setujuiTransfer(int id) async {
    return _ubahStatusTransfer(id, 'disetujui');
  }

  Future<bool> kirimTransfer(int id) async {
    return _ubahStatusTransfer(id, 'dikirim');
  }

  Future<bool> batalkanTransfer(int id) async {
    return _ubahStatusTransfer(id, 'dibatalkan');
  }

  Future<bool> tolakTransfer(int id, {required String alasan}) async {
    return _ubahStatusTransfer(id, 'ditolak', alasan: alasan);
  }

  Future<bool> _ubahStatusTransfer(int id, String status, {String? alasan}) async {
    _lastError = null;
    try {
      final res = await ApiService.patch('/gudang/transfer/$id/status', {
        'status': status,
        if (alasan != null) 'alasan': alasan,
      });
      if (res != null && res['status'] == 'success') {
        await Future.wait([
          fetchTransferFromApi(unitId: _lastFilterUnitId),
          fetchMutasiFromApi(unitId: _lastFilterUnitId),
        ]);
        return true;
      }
      _lastError = res?['message'] as String? ?? 'Gagal memperbarui status transfer.';
    } catch (e) {
      debugPrint('GudangProvider._ubahStatusTransfer error: $e');
      _lastError = 'Gagal memperbarui status transfer: $e';
    }

    notifyListeners();
    return false;
  }

  Future<bool> catatOpname(StokOpnameModel opname) async {
    _lastError = null;
    try {
      final res = await ApiService.post('/gudang/opname', {
        'unit_id': opname.unitId,
        'product_id': opname.productId,
        'stok_fisik': opname.stokFisik,
        'alasan': opname.alasan,
      });
      if (res != null && res['status'] == 'success') {
        await fetchOpnameFromApi(unitId: opname.unitId);
        return true;
      }
      _lastError = res?['message'] as String? ?? 'Gagal mencatat stok opname.';
    } catch (e) {
      debugPrint('GudangProvider.catatOpname error: $e');
      _lastError = 'Gagal mencatat stok opname: $e';
    }

    notifyListeners();
    return false;
  }
}
