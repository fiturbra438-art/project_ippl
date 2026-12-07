enum StatusTransfer { pending, disetujui, ditolak, dikirim, diterima, dibatalkan }

class TransferUnitOption {
  final int id;
  final String nama;
  final String jenisUsaha;
  final String lokasi;

  const TransferUnitOption({
    required this.id,
    required this.nama,
    this.jenisUsaha = '',
    this.lokasi = '',
  });
}

class UnitTransferProduct {
  final int id;
  final int unitId;
  final String nama;
  final String sku;
  final int stok;
  final int reservedQty;
  final int stokTersedia;
  final String satuan;

  const UnitTransferProduct({
    required this.id,
    required this.unitId,
    required this.nama,
    required this.sku,
    required this.stok,
    this.reservedQty = 0,
    required this.stokTersedia,
    this.satuan = 'pcs',
  });
}

class TransferStokModel {
  final int id;
  final int unitAsalId;
  final String namaUnitAsal;
  final int unitTujuanId;
  final String namaUnitTujuan;
  final int produkId;
  final String namaProduk;
  final int jumlah;
  final DateTime waktuKirim;
  DateTime? waktuTerima;
  final String? pemohon;
  final String? disetujuiOleh;
  final String? dikirimOleh;
  final String? diterimaOleh;
  final String? alasanPenolakan;
  final String? dibatalkanOleh;
  StatusTransfer status;

  TransferStokModel({
    required this.id,
    required this.unitAsalId,
    required this.namaUnitAsal,
    required this.unitTujuanId,
    required this.namaUnitTujuan,
    required this.produkId,
    required this.namaProduk,
    required this.jumlah,
    required this.waktuKirim,
    this.waktuTerima,
    this.pemohon,
    this.disetujuiOleh,
    this.dikirimOleh,
    this.diterimaOleh,
    this.alasanPenolakan,
    this.dibatalkanOleh,
    this.status = StatusTransfer.pending,
  });
}

class StokOpnameModel {
  final int id;
  final int unitId;
  final String namaUnit;
  final int productId;
  final String namaProduk;
  final int stokSistem;
  final int stokFisik;
  final String alasan;
  final DateTime tanggal;

  StokOpnameModel({
    required this.id,
    required this.unitId,
    required this.namaUnit,
    required this.productId,
    required this.namaProduk,
    required this.stokSistem,
    required this.stokFisik,
    required this.alasan,
    required this.tanggal,
  });

  int get selisih => stokFisik - stokSistem;
}

class MutasiStokModel {
  final int id;
  final String jenis; // 'MASUK', 'KELUAR'
  final String namaProduk;
  final int jumlah;
  final String sumberTujuan; // misal: Restok, Transfer dari/ke Unit
  final DateTime tanggal;

  MutasiStokModel({
    required this.id,
    required this.jenis,
    required this.namaProduk,
    required this.jumlah,
    required this.sumberTujuan,
    required this.tanggal,
  });
}
