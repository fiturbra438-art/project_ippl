class ProdukModel {
  final int id;
  final int unitId;
  final String nama;
  final String sku;
  final double hargaBeli;
  final double hargaJual;
  final int stok;
  final int minStok;
  final String tipe; // 'barang' | 'jasa' | 'rental'
  final String satuan; // 'pcs' | 'layanan' | 'jam' | 'hari' | 'sesi'

  ProdukModel({
    required this.id,
    required this.unitId,
    required this.nama,
    required this.sku,
    required this.hargaBeli,
    required this.hargaJual,
    required this.stok,
    this.minStok = 5,
    this.tipe = 'barang',
    this.satuan = 'pcs',
  });

  bool get isJasa => tipe == 'jasa';
  bool get isRental => tipe == 'rental';
  bool get isBarang => !isJasa && !isRental;

  double get marginKeuntungan => hargaJual - hargaBeli;
  bool get isStokKritis => !isJasa && stok <= minStok;
}
