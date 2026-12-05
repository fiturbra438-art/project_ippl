import 'package:flutter/material.dart';
import 'package:intl/intl.dart';
import 'package:provider/provider.dart';
import '../models/produk.dart';
import '../models/user_model.dart';
import '../providers/auth_provider.dart';
import '../providers/pos_provider.dart';
import '../providers/produk_provider.dart';
import '../providers/usaha_provider.dart';
import '../theme/app_theme.dart';
import '../widgets/responsive_layout.dart';
import '../widgets/app_navigator.dart';
import '../widgets/qris_payment_dialog.dart';
import '../widgets/qris_quick_charge_dialog.dart';
import 'dashboard_screen.dart';
import 'manager_dashboard_screen.dart';
import 'login_screen.dart';

class PosScreen extends StatefulWidget {
  const PosScreen({super.key});

  @override
  State<PosScreen> createState() => _PosScreenState();
}

class _PosScreenState extends State<PosScreen> {
  final TextEditingController _searchCtrl = TextEditingController();
  final currency = NumberFormat.currency(locale: 'id_ID', symbol: 'Rp ', decimalDigits: 0);

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _initPosUnitData());
  }

  Future<void> _initPosUnitData() async {
    if (!mounted) return;
    final pos = context.read<PosProvider>();
    final auth = context.read<AuthProvider>();
    final usahaProv = context.read<UsahaProvider>();
    final produkProv = context.read<ProdukProvider>();

    await usahaProv.fetchUsahaFromApi();
    if (!mounted) return;

    final currentUser = auth.currentUser;
    final isOwnerOrAuditor = currentUser?.role == UserRole.owner ||
        currentUser?.role == UserRole.auditor;
    final posUnits = usahaProv
        .getDaftarUsahaForUser(
          currentUser?.unitAksesIds ?? const <int>[],
          isOwnerOrAuditor,
        )
        .where((u) => u.hasPos)
        .toList();

    int targetUnitId = pos.activeUnitId;
    if (posUnits.isNotEmpty && !posUnits.any((u) => u.id == targetUnitId)) {
      final firstPos = posUnits.first;
      pos.setActiveUnit(firstPos.id, firstPos.nama);
      targetUnitId = firstPos.id;
    }

    if (targetUnitId > 0) {
      pos.initShiftStatus(targetUnitId);
      pos.loadActiveOrders(targetUnitId);
      produkProv.fetchProdukFromApi(unitId: targetUnitId);
    } else {
      produkProv.fetchProdukFromApi();
    }
  }

  @override
  Widget build(BuildContext context) {
    final isMobile = ResponsiveLayout.isMobile(context);
    final pos = context.watch<PosProvider>();
    final auth = context.watch<AuthProvider>();
    final isKasir = auth.currentUser?.role == UserRole.kasir;

    return Scaffold(
      appBar: AppBar(
        backgroundColor: AppTheme.surfaceWhite,
        elevation: 0,
        leading: isKasir
            ? IconButton(
                tooltip: 'Dashboard & Ringkasan Shift',
                icon: const Icon(Icons.analytics_outlined, color: AppTheme.primaryBlue),
                onPressed: () => _showKasirDashboardModal(context),
              )
            : IconButton(
                tooltip: 'Kembali ke Dashboard',
                icon: const Icon(Icons.arrow_back, color: AppTheme.textPrimary),
                onPressed: () {
                  if (auth.currentUser?.role == UserRole.manager) {
                    AppNavigator.backToDashboard(context, const ManagerDashboardScreen());
                  } else {
                    AppNavigator.backToDashboard(context, const DashboardScreen());
                  }
                },
              ),
        title: Row(
          children: [
            Flexible(
              child: Text(
                isKasir ? 'Kasir POS' : 'Mesin Kasir (POS)',
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(color: AppTheme.textPrimary, fontWeight: FontWeight.bold, fontSize: 18),
              ),
            ),
            const SizedBox(width: 12),
            Flexible(
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
                decoration: BoxDecoration(
                  color: AppTheme.lightBlueBg,
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(color: AppTheme.secondaryBlue.withAlpha(50)),
                ),
                child: Builder(
                  builder: (context) {
                    final usahaProv = context.watch<UsahaProvider>();
                    final currentUser = auth.currentUser;
                    final isOwnerOrAuditor =
                        currentUser?.role == UserRole.owner ||
                        currentUser?.role == UserRole.auditor;
                    final unitAkses = currentUser?.unitAksesIds ?? const <int>[];
                    final posUnits = usahaProv
                        .getDaftarUsahaForUser(unitAkses, isOwnerOrAuditor)
                        .where((u) => u.hasPos)
                        .toList();
                    final safeValue = posUnits.any((u) => u.id == pos.activeUnitId)
                        ? pos.activeUnitId
                        : null;

                    return DropdownButtonHideUnderline(
                      child: DropdownButton<int>(
                        value: safeValue,
                        isExpanded: true,
                        hint: const Text(
                          'Pilih Unit POS',
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 12,
                            fontWeight: FontWeight.bold,
                            color: AppTheme.primaryBlue,
                          ),
                        ),
                        items: posUnits.map((u) {
                          return DropdownMenuItem<int>(
                            value: u.id,
                            child: Text(
                              '📍 ${u.nama}',
                              overflow: TextOverflow.ellipsis,
                              style: const TextStyle(
                                fontSize: 12,
                                fontWeight: FontWeight.bold,
                                color: AppTheme.primaryBlue,
                              ),
                            ),
                          );
                        }).toList(),
                        onChanged: (val) {
                          if (val != null) {
                            final selected = posUnits.firstWhere((u) => u.id == val);
                            pos.setActiveUnit(val, selected.nama);
                            pos.initShiftStatus(val);
                            pos.loadActiveOrders(val);
                            context
                                .read<ProdukProvider>()
                                .fetchProdukFromApi(unitId: val);
                          }
                        },
                      ),
                    );
                  },
                ),
              ),
            ),
          ],
        ),
        actions: [
          // Pilihan Mode Operasional Kasir (Retail Toko, Rental/Sewa, Jasa/Layanan, Fleksibel)
          Container(
            margin: const EdgeInsets.symmetric(vertical: 8),
            padding: const EdgeInsets.symmetric(horizontal: 10),
            decoration: BoxDecoration(
              color: AppTheme.lightBlueBg,
              borderRadius: BorderRadius.circular(8),
              border: Border.all(color: AppTheme.secondaryBlue.withAlpha(80)),
            ),
            child: DropdownButtonHideUnderline(
              child: DropdownButton<ModeOperasiKasir>(
                value: pos.modeOperasi,
                icon: const Icon(Icons.tune_rounded, size: 16, color: AppTheme.primaryBlue),
                items: const [
                  DropdownMenuItem(
                    value: ModeOperasiKasir.fleksibel,
                    child: Text('⚙️ Mode Fleksibel (Semua)', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
                  ),
                  DropdownMenuItem(
                    value: ModeOperasiKasir.retail,
                    child: Text('🏪 Toko / Minimart (Retail)', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
                  ),
                  DropdownMenuItem(
                    value: ModeOperasiKasir.rental,
                    child: Text('⏱️ Rental / Sewa Barang', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
                  ),
                  DropdownMenuItem(
                    value: ModeOperasiKasir.jasa,
                    child: Text('🛠️ Jasa / Layanan & Servis', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
                  ),
                ],
                onChanged: (val) {
                  if (val != null) {
                    pos.setModeOperasi(val);
                  }
                },
              ),
            ),
          ),
          const SizedBox(width: 8),
          // Tombol Cepat Tagih via QRIS (Nominal Bebas)
          if (pos.activeUnitId > 0)
            Padding(
              padding: const EdgeInsets.only(right: 8),
              child: Tooltip(
                message: 'Buat Tagihan QRIS dengan Nominal Bebas',
                child: OutlinedButton.icon(
                  onPressed: () {
                    showDialog<void>(
                      context: context,
                      builder: (_) => QrisQuickChargeDialog(
                        unitId: pos.activeUnitId,
                        unitName: pos.activeUnitNama.isNotEmpty
                            ? pos.activeUnitNama
                            : 'Kasir POS',
                        onPaymentSuccess: () {
                          pos.initShiftStatus(pos.activeUnitId);
                          pos.loadActiveOrders(pos.activeUnitId);
                        },
                      ),
                    );
                  },
                  icon: const Icon(Icons.qr_code_2_rounded, size: 16, color: AppTheme.accentGreen),
                  label: const Text(
                    'Tagih QRIS',
                    style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.accentGreen),
                  ),
                  style: OutlinedButton.styleFrom(
                    side: const BorderSide(color: AppTheme.accentGreen),
                    padding: const EdgeInsets.symmetric(horizontal: 10),
                  ),
                ),
              ),
            ),
          // Tombol Monitoring Pelacak Rental Aktif & Status Jasa
          Tooltip(
            message: 'Pantau Barang Sedang Disewa & Jasa Bertugas',
            child: ElevatedButton.icon(
              onPressed: () => _showPelacakRentalDanJasaModal(context),
              icon: const Icon(Icons.assignment_turned_in_rounded, size: 16),
              label: Text(
                pos.activeOrders.isNotEmpty
                    ? 'Status Sewa/Jasa (${pos.activeOrders.length})'
                    : 'Status Sewa/Jasa',
                style: const TextStyle(fontSize: 12),
              ),
              style: ElevatedButton.styleFrom(
                backgroundColor: pos.activeOrders.any((o) => o['status'] == 'overdue')
                    ? const Color(0xFFDC2626)
                    : const Color(0xFF4F46E5),
                foregroundColor: Colors.white,
                padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
              ),
            ),
          ),
          const SizedBox(width: 8),
          IconButton(
            tooltip: 'Tambah Item Ad-Hoc / Custom Manual',
            icon: const Icon(Icons.add_shopping_cart_rounded, color: AppTheme.accentGreen),
            onPressed: () => _showTambahItemCustomDialog(context),
          ),
          IconButton(
            tooltip: 'Ringkasan / Dashboard Shift',
            icon: const Icon(Icons.pie_chart_outline_rounded, color: AppTheme.primaryBlue),
            onPressed: () => _showKasirDashboardModal(context),
          ),

          ElevatedButton.icon(
            onPressed: () => _showTutupShiftDialog(context),
            icon: const Icon(Icons.lock_clock_rounded, size: 16),
            label: const Text('Tutup Shift'),
            style: ElevatedButton.styleFrom(
              backgroundColor: const Color(0xFFDC2626),
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
            ),
          ),
          const SizedBox(width: 8),
          IconButton(
            tooltip: 'Keluar / Logout Kasir',
            icon: const Icon(Icons.logout_rounded, color: Color(0xFFEF4444)),
            onPressed: () => _showLogoutConfirmation(context),
          ),
          const SizedBox(width: 12),
        ],
      ),
      body: isMobile ? _buildMobileView(context) : _buildDesktopView(context),
    );
  }

  Widget _buildDesktopView(BuildContext context) {
    return Row(
      children: [
        // Panel Katalog Produk (Kiri)
        Expanded(
          flex: 6,
          child: Padding(
            padding: const EdgeInsets.all(20),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                _buildSearchBar(),
                const SizedBox(height: 16),
                Expanded(child: _buildProductCatalog()),
              ],
            ),
          ),
        ),
        // Panel Keranjang & Pembayaran (Kanan)
        Expanded(
          flex: 4,
          child: Container(
            decoration: const BoxDecoration(
              color: AppTheme.surfaceWhite,
              border: Border(left: BorderSide(color: AppTheme.cardBorder)),
            ),
            child: _buildCartPanel(context),
          ),
        ),
      ],
    );
  }

  Widget _buildMobileView(BuildContext context) {
    final pos = context.watch<PosProvider>();

    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.all(12),
          child: _buildSearchBar(),
        ),
        Expanded(child: _buildProductCatalog()),
        if (pos.keranjang.isNotEmpty)
          Container(
            padding: const EdgeInsets.all(16),
            decoration: const BoxDecoration(
              color: AppTheme.surfaceWhite,
              border: Border(top: BorderSide(color: AppTheme.cardBorder)),
            ),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text('${pos.keranjang.length} Produk Dipilih', style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                    Text(currency.format(pos.grandTotal), style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
                  ],
                ),
                ElevatedButton(
                  onPressed: () => _showMobileCartBottomSheet(context),
                  child: const Text('Lihat Keranjang & Bayar'),
                ),
              ],
            ),
          ),
      ],
    );
  }

  Widget _buildSearchBar() {
    return Row(
      children: [
        Expanded(
          child: TextField(
            controller: _searchCtrl,
            onChanged: (val) => context.read<ProdukProvider>().setSearchQuery(val),
            decoration: InputDecoration(
              hintText: 'Cari nama produk atau ketik SKU...',
              prefixIcon: const Icon(Icons.search_rounded, color: AppTheme.textSecondary),
              filled: true,
              fillColor: AppTheme.surfaceWhite,
              contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
              border: OutlineInputBorder(borderRadius: BorderRadius.circular(12), borderSide: const BorderSide(color: AppTheme.cardBorder)),
            ),
          ),
        ),
        const SizedBox(width: 10),
        IconButton.filledTonal(
          tooltip: 'Simulasi Scan Barcode Scanner',
          icon: const Icon(Icons.qr_code_scanner_rounded, color: AppTheme.primaryBlue),
          onPressed: () {
            // Simulasi scan barcode otomatis tambah produk pertama
            final produkList = context.read<ProdukProvider>().daftarProduk;
            if (produkList.isNotEmpty) {
              context.read<PosProvider>().tambahKeKeranjang(produkList.first);
              ScaffoldMessenger.of(context).showSnackBar(
                SnackBar(content: Text('Barcode discan: ${produkList.first.nama}')),
              );
            }
          },
        ),
        const SizedBox(width: 10),
        ElevatedButton.icon(
          onPressed: () => _showTambahItemCustomDialog(context),
          icon: const Icon(Icons.flash_on_rounded, size: 16),
          label: const Text('Input Manual / Jasa / Sewa', style: TextStyle(fontSize: 12)),
          style: ElevatedButton.styleFrom(
            backgroundColor: AppTheme.accentGreen,
            foregroundColor: Colors.white,
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
          ),
        ),
        const SizedBox(width: 10),
        ElevatedButton.icon(
          onPressed: () => _showTambahBarangDialog(context),
          icon: Icon(
            context.watch<AuthProvider>().canManagePrices
                ? Icons.add_rounded
                : Icons.lock_outline_rounded,
            size: 18,
          ),
          label: Text(
            context.watch<AuthProvider>().canManagePrices
                ? 'Tambah Barang (Manager)'
                : 'Tambah Barang',
            style: const TextStyle(fontSize: 13),
          ),
          style: ElevatedButton.styleFrom(
            backgroundColor: context.watch<AuthProvider>().canManagePrices
                ? AppTheme.primaryBlue
                : const Color(0xFF64748B),
            foregroundColor: Colors.white,
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
          ),
        ),
      ],
    );
  }

  Widget _buildProductCatalog() {
    final produkList = context.watch<ProdukProvider>().daftarProduk;

    if (produkList.isEmpty) {
      return Center(
        child: Container(
          padding: const EdgeInsets.all(28),
          decoration: BoxDecoration(
            color: AppTheme.surfaceWhite,
            borderRadius: BorderRadius.circular(16),
            border: Border.all(color: AppTheme.cardBorder),
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Icon(Icons.point_of_sale_rounded, size: 48, color: AppTheme.textMuted),
              const SizedBox(height: 12),
              const Text('Katalog Kasir Masih Kosong', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
              const SizedBox(height: 4),
              const Text('Tambahkan barang jualan atau menu pertama Anda melalui tombol di atas.', textAlign: TextAlign.center, style: TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
              const SizedBox(height: 14),
              ElevatedButton.icon(
                onPressed: () => _showTambahBarangDialog(context),
                icon: const Icon(Icons.add_rounded, size: 16),
                label: const Text('Tambah Menu Sekarang'),
              ),
            ],
          ),
        ),
      );
    }

    return GridView.builder(
      gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
        maxCrossAxisExtent: 220,
        mainAxisExtent: 170,
        crossAxisSpacing: 14,
        mainAxisSpacing: 14,
      ),
      itemCount: produkList.length,
      itemBuilder: (context, index) {
        final item = produkList[index];
        return InkWell(
          borderRadius: BorderRadius.circular(14),
          onTap: () => context.read<PosProvider>().tambahKeKeranjang(item),
          child: Container(
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              color: AppTheme.surfaceWhite,
              borderRadius: BorderRadius.circular(14),
              border: Border.all(color: AppTheme.cardBorder),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    CircleAvatar(
                      radius: 16,
                      backgroundColor: AppTheme.lightBlueBg,
                      child: const Icon(Icons.inventory_2_rounded, size: 16, color: AppTheme.primaryBlue),
                    ),
                    Text('Stok: ${item.stok}', style: TextStyle(fontSize: 11, color: item.isStokKritis ? const Color(0xFFDC2626) : AppTheme.textSecondary, fontWeight: FontWeight.bold)),
                  ],
                ),
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(item.nama, maxLines: 2, overflow: TextOverflow.ellipsis, style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 13)),
                    const SizedBox(height: 2),
                    Text(item.sku, style: const TextStyle(fontSize: 11, color: AppTheme.textMuted)),
                  ],
                ),
                Text(currency.format(item.hargaJual), style: const TextStyle(fontSize: 14, fontWeight: FontWeight.w800, color: AppTheme.primaryBlue)),
              ],
            ),
          ),
        );
      },
    );
  }

  Widget _buildCartPanel(BuildContext context) {
    final pos = context.watch<PosProvider>();

    return Padding(
      padding: const EdgeInsets.all(20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  const Text('Pesanan Pelanggan', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
                  Text(
                    'Mode: ${pos.modeOperasi.name.toUpperCase()}',
                    style: const TextStyle(fontSize: 11, color: AppTheme.primaryBlue, fontWeight: FontWeight.bold),
                  ),
                ],
              ),
              Row(
                children: [
                  IconButton(
                    tooltip: 'Atur Pelanggan / Catatan',
                    icon: const Icon(Icons.person_add_alt_1_rounded, size: 20, color: AppTheme.primaryBlue),
                    onPressed: () => _showAturPelangganModal(context),
                  ),
                  Text('${pos.keranjang.length} item', style: const TextStyle(color: AppTheme.textSecondary, fontSize: 13)),
                ],
              ),
            ],
          ),
          if (pos.namaPelanggan.isNotEmpty || pos.catatanTransaksi.isNotEmpty)
            Container(
              margin: const EdgeInsets.only(top: 8),
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
              decoration: BoxDecoration(
                color: AppTheme.lightBlueBg,
                borderRadius: BorderRadius.circular(8),
              ),
              child: Row(
                children: [
                  const Icon(Icons.info_outline, size: 14, color: AppTheme.primaryBlue),
                  const SizedBox(width: 6),
                  Expanded(
                    child: Text(
                      '${pos.namaPelanggan.isNotEmpty ? 'Pelanggan: ${pos.namaPelanggan} ' : ''}${pos.catatanTransaksi.isNotEmpty ? '(${pos.catatanTransaksi})' : ''}',
                      style: const TextStyle(fontSize: 11, color: AppTheme.primaryBlue, fontWeight: FontWeight.w600),
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                ],
              ),
            ),
          const Divider(height: 20, color: AppTheme.cardBorder),
          Expanded(
            child: pos.keranjang.isEmpty
                ? const Center(child: Text('Keranjang kosong. Klik produk di sebelah kiri atau klik "Input Manual / Jasa / Sewa".', textAlign: TextAlign.center, style: TextStyle(color: AppTheme.textMuted)))
                : ListView.separated(
                    itemCount: pos.keranjang.length,
                    separatorBuilder: (_, __) => const Divider(height: 12, color: AppTheme.cardBorder),
                    itemBuilder: (context, index) {
                      final c = pos.keranjang[index];
                      return InkWell(
                        onTap: () => _showEditCartItemDialog(context, c),
                        borderRadius: BorderRadius.circular(8),
                        child: Container(
                          padding: const EdgeInsets.symmetric(vertical: 4, horizontal: 4),
                          child: Row(
                            children: [
                              // Icon penanda tipe (Barang, Rental, Jasa)
                              Container(
                                padding: const EdgeInsets.all(6),
                                decoration: BoxDecoration(
                                  color: c.tipe == ItemType.rental
                                      ? const Color(0xFFFEF3C7)
                                      : c.tipe == ItemType.jasa
                                          ? const Color(0xFFE0E7FF)
                                          : AppTheme.lightBlueBg,
                                  borderRadius: BorderRadius.circular(8),
                                ),
                                child: Icon(
                                  c.tipe == ItemType.rental
                                      ? Icons.timer_outlined
                                      : c.tipe == ItemType.jasa
                                          ? Icons.build_circle_outlined
                                          : Icons.shopping_bag_outlined,
                                  size: 16,
                                  color: c.tipe == ItemType.rental
                                      ? const Color(0xFFD97706)
                                      : c.tipe == ItemType.jasa
                                          ? const Color(0xFF4338CA)
                                          : AppTheme.primaryBlue,
                                ),
                              ),
                              const SizedBox(width: 8),
                              Expanded(
                                child: Column(
                                  crossAxisAlignment: CrossAxisAlignment.start,
                                  children: [
                                    Row(
                                      children: [
                                        Flexible(
                                          child: Text(
                                            c.customNama,
                                            maxLines: 1,
                                            overflow: TextOverflow.ellipsis,
                                            style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 13),
                                          ),
                                        ),
                                        const SizedBox(width: 4),
                                        const Icon(Icons.edit_note_rounded, size: 14, color: AppTheme.textMuted),
                                      ],
                                    ),
                                    Text(
                                      c.tipe == ItemType.rental
                                          ? '${currency.format(c.customHarga)} / ${c.unitDurasi} (x ${c.durasiSewa} ${c.unitDurasi})'
                                          : currency.format(c.customHarga),
                                      style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary),
                                    ),
                                    if (c.catatan.isNotEmpty)
                                      Text(
                                        'Ket: ${c.catatan}',
                                        style: const TextStyle(fontSize: 10, color: AppTheme.textMuted, fontStyle: FontStyle.italic),
                                      ),
                                    if (c.diskonNominal > 0)
                                      Text(
                                        'Diskon item: -${currency.format(c.diskonNominal)}',
                                        style: const TextStyle(fontSize: 10, color: Color(0xFFDC2626), fontWeight: FontWeight.bold),
                                      ),
                                  ],
                                ),
                              ),
                              Row(
                                children: [
                                  IconButton(
                                    icon: const Icon(Icons.remove_circle_outline, size: 18, color: AppTheme.textSecondary),
                                    onPressed: () => pos.ubahKuantitasById(c.id, -1),
                                  ),
                                  Text('${c.kuantitas}', style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 13)),
                                  IconButton(
                                    icon: const Icon(Icons.add_circle_outline, size: 18, color: AppTheme.primaryBlue),
                                    onPressed: () => pos.ubahKuantitasById(c.id, 1),
                                  ),
                                ],
                              ),
                              const SizedBox(width: 8),
                              Text(currency.format(c.subtotal), style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 13)),
                            ],
                          ),
                        ),
                      );
                    },
                  ),
          ),
          const Divider(height: 20, color: AppTheme.cardBorder),
          // Diskon dan Metode Pembayaran
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              const Text('Diskon Promo', style: TextStyle(fontSize: 13, color: AppTheme.textSecondary)),
              Row(
                children: [0, 5, 10].map((d) {
                  final isSelected = pos.diskonPersen == d.toDouble();
                  return Padding(
                    padding: const EdgeInsets.only(left: 4),
                    child: ChoiceChip(
                      label: Text('$d%'),
                      selected: isSelected,
                      selectedColor: AppTheme.lightBlueBg,
                      labelStyle: TextStyle(fontSize: 11, color: isSelected ? AppTheme.primaryBlue : AppTheme.textSecondary, fontWeight: FontWeight.bold),
                      onSelected: (_) => pos.setDiskon(d.toDouble()),
                    ),
                  );
                }).toList(),
              ),
            ],
          ),
          const SizedBox(height: 10),
          // Pilihan Metode Pembayaran Tetap (Selalu Terlihat: Tunai, QRIS, Transfer Bank, Kartu Debit)
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text(
                'Metode Pembayaran',
                style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: AppTheme.textSecondary),
              ),
              const SizedBox(height: 6),
              Wrap(
                spacing: 6,
                runSpacing: 6,
                children: [
                  _buildMetodeBayarChip(
                    pos: pos,
                    metode: MetodeBayar.tunai,
                    label: 'Tunai',
                    icon: Icons.payments_outlined,
                  ),
                  _buildMetodeBayarChip(
                    pos: pos,
                    metode: MetodeBayar.qris,
                    label: 'QRIS',
                    icon: Icons.qr_code_2_rounded,
                  ),
                  _buildMetodeBayarChip(
                    pos: pos,
                    metode: MetodeBayar.transferBank,
                    label: 'Transfer Bank',
                    icon: Icons.account_balance_rounded,
                  ),
                  _buildMetodeBayarChip(
                    pos: pos,
                    metode: MetodeBayar.kartuDebit,
                    label: 'Kartu Debit',
                    icon: Icons.credit_card_rounded,
                  ),
                ],
              ),
            ],
          ),
          const SizedBox(height: 12),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              const Text('Total Pembayaran', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 15)),
              Text(currency.format(pos.grandTotal), style: const TextStyle(fontWeight: FontWeight.w900, fontSize: 18, color: AppTheme.primaryBlue)),
            ],
          ),
          const SizedBox(height: 16),
          SizedBox(
            width: double.infinity,
            height: 48,
            child: ElevatedButton.icon(
              onPressed: pos.keranjang.isEmpty
                  ? null
                  : () {
                      if (pos.metodeBayar == MetodeBayar.qris) {
                        _startQrisPaymentFlow(context);
                      } else {
                        _showStrukDialog(context);
                      }
                    },
              icon: Icon(
                pos.metodeBayar == MetodeBayar.qris
                    ? Icons.qr_code_2_rounded
                    : Icons.print_rounded,
                size: 20,
              ),
              label: Text(
                pos.metodeBayar == MetodeBayar.qris
                    ? 'Buat QRIS & Bayar'
                    : 'Bayar (${pos.metodeBayarLabel}) & Cetak Struk',
                style: const TextStyle(fontWeight: FontWeight.bold),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildMetodeBayarChip({
    required PosProvider pos,
    required MetodeBayar metode,
    required String label,
    required IconData icon,
  }) {
    final isSelected = pos.metodeBayar == metode;
    return ChoiceChip(
      avatar: Icon(
        icon,
        size: 16,
        color: isSelected ? AppTheme.primaryBlue : AppTheme.textSecondary,
      ),
      label: Text(label),
      selected: isSelected,
      selectedColor: AppTheme.lightBlueBg,
      backgroundColor: AppTheme.surfaceWhite,
      side: BorderSide(
        color: isSelected ? AppTheme.primaryBlue : AppTheme.cardBorder,
        width: isSelected ? 1.5 : 1,
      ),
      labelStyle: TextStyle(
        fontSize: 12,
        fontWeight: isSelected ? FontWeight.bold : FontWeight.w500,
        color: isSelected ? AppTheme.primaryBlue : AppTheme.textPrimary,
      ),
      showCheckmark: false,
      onSelected: (_) => pos.setMetodeBayar(metode),
    );
  }

  void _showMobileCartBottomSheet(BuildContext context) {
    showModalBottomSheet(
      context: context,
      isScrollControlled: true,
      backgroundColor: Colors.white,
      shape: const RoundedRectangleBorder(borderRadius: BorderRadius.vertical(top: Radius.circular(20))),
      builder: (ctx) => SizedBox(
        height: MediaQuery.of(context).size.height * 0.75,
        child: _buildCartPanel(context),
      ),
    );
  }

  Future<void> _startQrisPaymentFlow(BuildContext dialogContext) async {
    final pos = Provider.of<PosProvider>(dialogContext, listen: false);
    final produkProv = Provider.of<ProdukProvider>(dialogContext, listen: false);
    final messenger = ScaffoldMessenger.of(dialogContext);

    // Tampilkan indikator loading singkat saat membuat QRIS dinamis
    showDialog(
      context: dialogContext,
      barrierDismissible: false,
      builder: (_) => const Center(child: CircularProgressIndicator()),
    );

    final session = await pos.createQrisPayment(pos.activeUnitId);
    if (!mounted) return;
    Navigator.of(context, rootNavigator: true).pop();

    if (session == null) {
      messenger.showSnackBar(
        SnackBar(
          backgroundColor: const Color(0xFFDC2626),
          content: Text(pos.lastError ?? 'Gagal membuat pembayaran QRIS.'),
        ),
      );
      return;
    }

    int? paidTrxId;
    await showDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (_) => QrisPaymentDialog(
        initialSession: session,
        unitName: pos.activeUnitNama.isNotEmpty ? pos.activeUnitNama : 'Kasir POS',
        onPollStatus: pos.fetchQrisPaymentStatus,
        onCancel: pos.cancelQrisPayment,
        onConfirmManual: pos.confirmQrisManual,
        onMockPay: session.mockMode ? pos.triggerMockQrisPay : null,
        onPaymentCompleted: (paid) {
          paidTrxId = paid.trxId;
          pos.checkoutBerhasil();
          pos.initShiftStatus(pos.activeUnitId);
          pos.loadActiveOrders(pos.activeUnitId);
          produkProv.fetchProdukFromApi(unitId: pos.activeUnitId);
        },
      ),
    );

    if (paidTrxId != null && mounted) {
      messenger.showSnackBar(
        SnackBar(
          backgroundColor: AppTheme.accentGreen,
          content: Text(
            'Pembayaran QRIS berhasil! Transaksi #$paidTrxId telah dicatat ke PostgreSQL.',
          ),
        ),
      );
    }
  }

  void _showStrukDialog(BuildContext context) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final total = pos.grandTotal;

    showDialog(
      context: context,
      builder: (ctx) => AlertDialog(
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        title: Row(
          children: const [
            Icon(Icons.receipt_long_rounded, color: AppTheme.accentGreen),
            SizedBox(width: 8),
            Text('Struk Pembayaran Sukses', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
          ],
        ),
        content: SizedBox(
          width: 360,
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Center(
                  child: Column(
                    children: [
                      Text(pos.activeUnitNama.isNotEmpty ? pos.activeUnitNama.toUpperCase() : 'MULTI USAHA POS', style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 15)),
                      Text('Sistem Kasir Serbaguna • Mode: ${pos.modeOperasi.name.toUpperCase()}', style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary)),
                    ],
                  ),
                ),
                if (pos.namaPelanggan.isNotEmpty) ...[
                  const SizedBox(height: 8),
                  Text('Pelanggan: ${pos.namaPelanggan}', style: const TextStyle(fontSize: 12, fontWeight: FontWeight.bold)),
                ],
                const Divider(height: 20),
                // Daftar item belanja
                ...pos.keranjang.map((item) {
                  return Padding(
                    padding: const EdgeInsets.symmetric(vertical: 4),
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                '[${item.tipe.name.toUpperCase()}] ${item.customNama}',
                                style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 12),
                              ),
                              if (item.tipe == ItemType.rental)
                                Text('Durasi: ${item.durasiSewa} ${item.unitDurasi} @ ${currency.format(item.customHarga)}', style: const TextStyle(fontSize: 10, color: AppTheme.textMuted)),
                              if (item.catatan.isNotEmpty)
                                Text('Catatan: ${item.catatan}', style: const TextStyle(fontSize: 10, color: AppTheme.textMuted, fontStyle: FontStyle.italic)),
                              if (item.diskonNominal > 0)
                                Text('Diskon item: -${currency.format(item.diskonNominal)}', style: const TextStyle(fontSize: 10, color: Color(0xFFDC2626))),
                            ],
                          ),
                        ),
                        Text(
                          '${item.kuantitas}x  ${currency.format(item.subtotal)}',
                          style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 12),
                        ),
                      ],
                    ),
                  );
                }),
                const Divider(height: 20),
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    const Text('Subtotal', style: TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                    Text(currency.format(pos.subtotal), style: const TextStyle(fontSize: 12)),
                  ],
                ),
                if (pos.diskonPersen > 0) ...[
                  const SizedBox(height: 4),
                  Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      Text('Diskon Global (${pos.diskonPersen.toInt()}%)', style: const TextStyle(fontSize: 12, color: Color(0xFFDC2626))),
                      Text('- ${currency.format(pos.nominalDiskon)}', style: const TextStyle(fontSize: 12, color: Color(0xFFDC2626), fontWeight: FontWeight.bold)),
                    ],
                  ),
                ],
                const SizedBox(height: 6),
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    const Text('Total Transaksi', style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold)),
                    Text(currency.format(total), style: const TextStyle(fontWeight: FontWeight.w900, fontSize: 15, color: AppTheme.primaryBlue)),
                  ],
                ),
                const SizedBox(height: 6),
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    const Text('Metode Pembayaran', style: TextStyle(fontSize: 12)),
                    Text(pos.metodeBayarLabel, style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 12)),
                  ],
                ),
                const Divider(height: 20),
                const Text('Struk dapat dicetak ke printer Bluetooth thermal 58/80mm atau dikirim ke WhatsApp.', textAlign: TextAlign.center, style: TextStyle(fontSize: 11, color: AppTheme.textMuted)),
              ],
            ),
          ),
        ),
        actions: [
          OutlinedButton.icon(
            onPressed: () async {
              final messenger = ScaffoldMessenger.of(context);
              final produkProv = Provider.of<ProdukProvider>(context, listen: false);
              final ok = await pos.checkoutAPI(
                pos.activeUnitId,
                pos.metodeBayarLabel,
                keterangan: 'Order Kasir POS - Struk Digital',
              );
              if (ok) {
                pos.initShiftStatus(pos.activeUnitId);
                pos.loadActiveOrders(pos.activeUnitId);
                produkProv.fetchProdukFromApi(unitId: pos.activeUnitId);
              }
              if (ctx.mounted) Navigator.pop(ctx);
              if (mounted) {
                messenger.showSnackBar(
                  SnackBar(
                    backgroundColor: ok ? AppTheme.accentGreen : const Color(0xFFDC2626),
                    content: Text(ok ? 'Transaksi berhasil dicatat ke PostgreSQL & struk digital dikirim via WhatsApp' : (pos.lastError ?? 'Gagal memproses transaksi.')),
                  ),
                );
              }
            },
            icon: const Icon(Icons.share_rounded, size: 16),
            label: const Text('Kirim Digital'),
          ),
          ElevatedButton.icon(
            onPressed: () async {
              final messenger = ScaffoldMessenger.of(context);
              final produkProv = Provider.of<ProdukProvider>(context, listen: false);
              final ok = await pos.checkoutAPI(
                pos.activeUnitId,
                pos.metodeBayarLabel,
                keterangan: 'Order Kasir POS - Struk Thermal',
              );
              if (ok) {
                pos.initShiftStatus(pos.activeUnitId);
                pos.loadActiveOrders(pos.activeUnitId);
                produkProv.fetchProdukFromApi(unitId: pos.activeUnitId);
              }
              if (ctx.mounted) Navigator.pop(ctx);
              if (mounted) {
                messenger.showSnackBar(
                  SnackBar(
                    backgroundColor: ok ? AppTheme.accentGreen : const Color(0xFFDC2626),
                    content: Text(ok ? 'Transaksi berhasil diproses ke database & mencetak thermal...' : (pos.lastError ?? 'Gagal memproses transaksi.')),
                  ),
                );
              }
            },
            icon: const Icon(Icons.print_rounded, size: 16),
            label: const Text('Cetak Thermal'),
          ),
        ],
      ),
    );
  }

  // DIALOG BUKA SHIFT KASIR
  void _showBukaShiftDialog(BuildContext context) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final modalCtrl = TextEditingController(text: pos.modalAwal > 0 ? pos.modalAwal.round().toString() : '50000');

    showDialog(
      context: context,
      builder: (ctx) => AlertDialog(
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        title: Row(
          children: const [
            Icon(Icons.add_circle_outline_rounded, color: AppTheme.primaryBlue),
            SizedBox(width: 8),
            Text('Buka Shift Kasir Baru', style: TextStyle(fontWeight: FontWeight.bold)),
          ],
        ),
        content: SizedBox(
          width: 340,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('Unit: ${pos.activeUnitNama}', style: const TextStyle(fontWeight: FontWeight.w600, color: AppTheme.textSecondary)),
              const SizedBox(height: 12),
              TextField(
                controller: modalCtrl,
                keyboardType: TextInputType.number,
                decoration: const InputDecoration(
                  labelText: 'Modal Awal Kas Laci (Rp) *',
                  hintText: '50000',
                  border: OutlineInputBorder(),
                  prefixIcon: Icon(Icons.account_balance_wallet_rounded, color: AppTheme.primaryBlue),
                ),
              ),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx),
            child: const Text('Batal'),
          ),
          ElevatedButton(
            style: ElevatedButton.styleFrom(backgroundColor: AppTheme.primaryBlue),
            onPressed: () async {
              final modal = double.tryParse(modalCtrl.text) ?? 50000;
              final ok = await pos.bukaShiftAPI(pos.activeUnitId, modal);
              if (ctx.mounted) Navigator.pop(ctx);
              if (context.mounted) {
                ScaffoldMessenger.of(context).showSnackBar(
                  SnackBar(
                    backgroundColor: ok ? AppTheme.accentGreen : const Color(0xFFDC2626),
                    content: Text(ok ? 'Shift kasir berhasil dibuka dengan modal ${currency.format(modal)}' : (pos.lastError ?? 'Gagal membuka shift kasir.')),
                  ),
                );
              }
            },
            child: const Text('Mulai Shift'),
          ),
        ],
      ),
    );
  }

  // DIALOG LOGOUT KASIR
  void _showLogoutConfirmation(BuildContext context) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final auth = Provider.of<AuthProvider>(context, listen: false);

    showDialog(
      context: context,
      builder: (ctx) => AlertDialog(
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        title: Row(
          children: const [
            Icon(Icons.logout_rounded, color: Color(0xFFDC2626)),
            SizedBox(width: 8),
            Text('Keluar Akun Kasir', style: TextStyle(fontWeight: FontWeight.bold)),
          ],
        ),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('Apakah kasir "${auth.currentUser?.nama ?? "Kasir"}" yakin ingin keluar dari sesi POS?'),
            if (pos.shiftIsOpen) ...[
              const SizedBox(height: 12),
              Container(
                padding: const EdgeInsets.all(12),
                decoration: BoxDecoration(
                  color: const Color(0xFFFEF3C7),
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(color: const Color(0xFFF59E0B)),
                ),
                child: Row(
                  children: const [
                    Icon(Icons.warning_amber_rounded, color: Color(0xFFD97706), size: 20),
                    SizedBox(width: 8),
                    Expanded(
                      child: Text(
                        'Perhatian: Shift kasir masih berstatus TERBUKA. Disarankan menutup shift terlebih dahulu agar kas laci tercatat rapi.',
                        style: TextStyle(fontSize: 12, color: Color(0xFF92400E)),
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx),
            child: const Text('Batal'),
          ),
          if (pos.shiftIsOpen)
            OutlinedButton(
              onPressed: () {
                Navigator.pop(ctx);
                _showTutupShiftDialog(context);
              },
              child: const Text('Tutup Shift Dulu'),
            ),
          ElevatedButton(
            style: ElevatedButton.styleFrom(backgroundColor: const Color(0xFFDC2626)),
            onPressed: () {
              Navigator.pop(ctx);
              auth.logout();
              AppNavigator.pushReplacementFullscreen(context, const LoginScreen());
            },
            child: const Text('Ya, Keluar Akun'),
          ),
        ],
      ),
    );
  }

  // MODAL MINI DASHBOARD & RINGKASAN SHIFT KASIR
  void _showKasirDashboardModal(BuildContext context) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final auth = Provider.of<AuthProvider>(context, listen: false);

    showModalBottomSheet(
      context: context,
      isScrollControlled: true,
      backgroundColor: Colors.transparent,
      builder: (ctx) => Container(
        padding: const EdgeInsets.all(24),
        decoration: const BoxDecoration(
          color: AppTheme.surfaceWhite,
          borderRadius: BorderRadius.vertical(top: Radius.circular(24)),
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Row(
                  children: [
                    CircleAvatar(
                      backgroundColor: AppTheme.lightBlueBg,
                      child: const Icon(Icons.point_of_sale_rounded, color: AppTheme.primaryBlue),
                    ),
                    const SizedBox(width: 12),
                    Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        const Text(
                          'Dashboard Shift Kasir',
                          style: TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: AppTheme.textPrimary),
                        ),
                        Text(
                          'Petugas: ${auth.currentUser?.nama ?? "Kasir"} | Unit: ${pos.activeUnitNama}',
                          style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary),
                        ),
                      ],
                    ),
                  ],
                ),
                IconButton(
                  icon: const Icon(Icons.close_rounded),
                  onPressed: () => Navigator.pop(ctx),
                ),
              ],
            ),
            const Divider(height: 28),
            // KARTU METRIK SHIFT
            Row(
              children: [
                Expanded(
                  child: _buildMetricCard(
                    title: 'Status Shift',
                    value: pos.shiftIsOpen ? 'TERBUKA' : 'TERTUTUP',
                    subtitle: pos.waktuBukaShift.isNotEmpty ? 'Buka: ${pos.waktuBukaShift}' : 'Belum buka shift',
                    icon: pos.shiftIsOpen ? Icons.check_circle_outline_rounded : Icons.lock_outline_rounded,
                    color: pos.shiftIsOpen ? AppTheme.accentGreen : const Color(0xFFDC2626),
                  ),
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: _buildMetricCard(
                    title: 'Total Transaksi',
                    value: '${pos.totalTransaksiShift} Struk',
                    subtitle: 'Pesanan terselesaikan',
                    icon: Icons.receipt_long_rounded,
                    color: AppTheme.primaryBlue,
                  ),
                ),
              ],
            ),
            const SizedBox(height: 12),
            Row(
              children: [
                Expanded(
                  child: _buildMetricCard(
                    title: 'Modal Awal Kasir',
                    value: currency.format(pos.modalAwal),
                    subtitle: 'Uang kembalian awal',
                    icon: Icons.account_balance_wallet_outlined,
                    color: const Color(0xFF6366F1),
                  ),
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: _buildMetricCard(
                    title: 'Total Penjualan Shift',
                    value: currency.format(pos.totalPenjualanShift),
                    subtitle: 'Tunai: ${currency.format(pos.totalPenjualanTunai)}',
                    icon: Icons.monetization_on_outlined,
                    color: const Color(0xFF059669),
                  ),
                ),
              ],
            ),
            const SizedBox(height: 16),
            Container(
              padding: const EdgeInsets.all(14),
              decoration: BoxDecoration(
                color: AppTheme.backgroundLight,
                borderRadius: BorderRadius.circular(12),
                border: Border.all(color: AppTheme.cardBorder),
              ),
              child: Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Text('Total Uang Seharusnya di Laci (Tunai)', style: TextStyle(fontSize: 12, fontWeight: FontWeight.w600, color: AppTheme.textSecondary)),
                      const SizedBox(height: 4),
                      Text(
                        currency.format(pos.modalAwal + pos.totalPenjualanTunai),
                        style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: AppTheme.textPrimary),
                      ),
                    ],
                  ),
                  ElevatedButton.icon(
                    style: ElevatedButton.styleFrom(backgroundColor: AppTheme.primaryBlue),
                    onPressed: () {
                      Navigator.pop(ctx);
                      _showBukaShiftDialog(context);
                    },
                    icon: const Icon(Icons.add_circle_outline_rounded, size: 16),
                    label: Text(pos.shiftIsOpen ? 'Perbarui Modal' : 'Buka Shift Baru'),
                  ),
                ],
              ),
            ),
            const SizedBox(height: 20),
            Row(
              children: [
                Expanded(
                  child: OutlinedButton.icon(
                    style: OutlinedButton.styleFrom(
                      foregroundColor: const Color(0xFFDC2626),
                      side: const BorderSide(color: Color(0xFFDC2626)),
                      padding: const EdgeInsets.symmetric(vertical: 14),
                    ),
                    onPressed: () {
                      Navigator.pop(ctx);
                      _showLogoutConfirmation(context);
                    },
                    icon: const Icon(Icons.logout_rounded),
                    label: const Text('Keluar dari Akun Kasir'),
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildMetricCard({
    required String title,
    required String value,
    required String subtitle,
    required IconData icon,
    required Color color,
  }) {
    return Container(
      padding: const EdgeInsets.all(14),
      decoration: BoxDecoration(
        color: color.withAlpha(15),
        borderRadius: BorderRadius.circular(12),
        border: Border.all(color: color.withAlpha(50)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Text(title, style: TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: color)),
              Icon(icon, size: 18, color: color),
            ],
          ),
          const SizedBox(height: 8),
          Text(value, style: const TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: AppTheme.textPrimary)),
          const SizedBox(height: 4),
          Text(subtitle, style: const TextStyle(fontSize: 10, color: AppTheme.textSecondary)),
        ],
      ),
    );
  }

  void _showTutupShiftDialog(BuildContext context) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final ekspektasiKasLaci = pos.modalAwal + pos.totalPenjualanTunai;
    final uangFisikCtrl = TextEditingController(text: ekspektasiKasLaci.toStringAsFixed(0));

    showDialog(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (dialogCtx, setDialogState) {
          final fisik = double.tryParse(uangFisikCtrl.text) ?? 0;
          final tercatatSistem = pos.modalAwal + pos.totalPenjualanTunai;
          final selisih = fisik - tercatatSistem;

          return AlertDialog(
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
            title: const Text('Rekap Tutup Shift Kasir', style: TextStyle(fontWeight: FontWeight.bold)),
            content: SizedBox(
              width: 360,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Kas Modal Awal: ${currency.format(pos.modalAwal)}', style: const TextStyle(fontSize: 13)),
                  Text('Penjualan Tunai Shift Ini: ${currency.format(pos.totalPenjualanTunai)}', style: const TextStyle(fontSize: 13)),
                  Text('Penjualan Non-Tunai (QRIS/Transfer): ${currency.format(pos.totalPenjualanNonTunai)}', style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                  const SizedBox(height: 4),
                  Text('Total Seharusnya di Laci: ${currency.format(tercatatSistem)}', style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 14)),
                  const Divider(height: 20),
                  const Text('Hitung Uang Fisik di Laci Kasir:', style: TextStyle(fontWeight: FontWeight.w600, fontSize: 13)),
                  const SizedBox(height: 8),
                  TextField(
                    controller: uangFisikCtrl,
                    keyboardType: TextInputType.number,
                    onChanged: (_) => setDialogState(() {}),
                    decoration: const InputDecoration(labelText: 'Uang Fisik (Rp)', border: OutlineInputBorder()),
                  ),
                  const SizedBox(height: 12),
                  Container(
                    padding: const EdgeInsets.all(10),
                    decoration: BoxDecoration(
                      color: selisih == 0 ? AppTheme.lightGreenBg : const Color(0xFFFEF2F2),
                      borderRadius: BorderRadius.circular(8),
                      border: Border.all(color: selisih == 0 ? const Color(0xFFA7F3D0) : const Color(0xFFFECACA)),
                    ),
                    child: Row(
                      mainAxisAlignment: MainAxisAlignment.spaceBetween,
                      children: [
                        Text(selisih == 0 ? 'Status Kas: Sesuai' : 'Selisih Kas:', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 13, color: selisih == 0 ? AppTheme.accentGreen : const Color(0xFFDC2626))),
                        Text(currency.format(selisih), style: TextStyle(fontWeight: FontWeight.bold, fontSize: 14, color: selisih == 0 ? AppTheme.accentGreen : const Color(0xFFDC2626))),
                      ],
                    ),
                  ),
                ],
              ),
            ),
            actions: [
              TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Batal')),
              ElevatedButton(
                onPressed: () async {
                  final messenger = ScaffoldMessenger.of(context);
                  final ok = await pos.tutupShiftAPI(fisik);
                  if (ctx.mounted) Navigator.pop(ctx);
                  if (mounted) {
                    messenger.showSnackBar(
                      SnackBar(
                        backgroundColor: ok ? AppTheme.accentGreen : const Color(0xFFDC2626),
                        content: Text(ok ? 'Shift kasir berhasil ditutup & dicatat ke PostgreSQL' : 'Gagal menutup shift di database'),
                      ),
                    );
                  }
                },
                child: const Text('Konfirmasi Tutup Shift'),
              ),
            ],
          );
        },
      ),
    );
  }

  void _showTambahBarangDialog(BuildContext context) {
    final auth = context.read<AuthProvider>();
    final isManagerOrOwner = auth.canManagePrices;
    final userRoleLabel = auth.currentUser?.role.label ?? 'Kasir';

    final namaCtrl = TextEditingController();
    final skuCtrl = TextEditingController();
    final hargaBeliCtrl = TextEditingController();
    final hargaJualCtrl = TextEditingController();
    final marginPercentCtrl = TextEditingController(text: '40');
    final stokCtrl = TextEditingController(text: '10');
    final minStokCtrl = TextEditingController(text: '5');

    final pos = context.read<PosProvider>();
    final activeUnitId = pos.activeUnitId;
    final activeUnitNama = pos.activeUnitNama;

    // Generate random SKU default
    skuCtrl.text = 'PRD-${DateTime.now().millisecondsSinceEpoch.toString().substring(8)}';

    showDialog(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (dialogCtx, setDialogState) {
          void hitungHargaJualOtomatis() {
            final beli = double.tryParse(hargaBeliCtrl.text) ?? 0.0;
            final marginPct = double.tryParse(marginPercentCtrl.text) ?? 0.0;
            if (beli > 0) {
              final jual = beli + (beli * (marginPct / 100.0));
              hargaJualCtrl.text = jual.round().toString();
            }
          }

          return AlertDialog(
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
            title: Row(
              children: [
                Container(
                  padding: const EdgeInsets.all(8),
                  decoration: BoxDecoration(
                    color: isManagerOrOwner ? AppTheme.lightBlueBg : const Color(0xFFFEF3C7),
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: Icon(
                    isManagerOrOwner ? Icons.add_shopping_cart_rounded : Icons.lock_person_rounded,
                    color: isManagerOrOwner ? AppTheme.primaryBlue : const Color(0xFFD97706),
                    size: 20,
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Text('Tambah Produk Kasir', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
                      Text(
                        isManagerOrOwner
                            ? 'Otoritas: $userRoleLabel (Berhak Atur HPP & Margin)'
                            : 'Login: $userRoleLabel (Harga Ditentukan oleh Manager)',
                        style: TextStyle(
                          fontSize: 11,
                          fontWeight: FontWeight.w600,
                          color: isManagerOrOwner ? AppTheme.primaryBlue : const Color(0xFFD97706),
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
            content: SizedBox(
              width: 480,
              child: SingleChildScrollView(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Container(
                      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                      decoration: BoxDecoration(
                        color: const Color(0xFFF1F5F9),
                        borderRadius: BorderRadius.circular(8),
                      ),
                      child: Row(
                        children: [
                          const Icon(Icons.storefront_rounded, size: 16, color: AppTheme.textSecondary),
                          const SizedBox(width: 8),
                          Expanded(
                            child: Text(
                              'Unit Usaha: $activeUnitNama (ID #$activeUnitId)',
                              style: const TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.textPrimary),
                            ),
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(height: 16),
                    TextField(
                      controller: namaCtrl,
                      decoration: const InputDecoration(
                        labelText: 'Nama Produk / Menu *',
                        hintText: 'Contoh: Es Kopi Susu Aren',
                        border: OutlineInputBorder(),
                      ),
                    ),
                    const SizedBox(height: 12),
                    Row(
                      children: [
                        Expanded(
                          child: TextField(
                            controller: skuCtrl,
                            decoration: const InputDecoration(
                              labelText: 'Kode / SKU *',
                              border: OutlineInputBorder(),
                            ),
                          ),
                        ),
                        const SizedBox(width: 10),
                        Expanded(
                          child: TextField(
                            controller: stokCtrl,
                            keyboardType: TextInputType.number,
                            decoration: const InputDecoration(
                              labelText: 'Stok Awal *',
                              border: OutlineInputBorder(),
                            ),
                          ),
                        ),
                      ],
                    ),
                    const SizedBox(height: 14),

                    // KOTAK PENGATURAN HARGA BERDASARKAN WEWENANG MANAGER VS KASIR
                    if (isManagerOrOwner) ...[
                      Container(
                        padding: const EdgeInsets.all(12),
                        decoration: BoxDecoration(
                          color: AppTheme.lightBlueBg.withAlpha(80),
                          borderRadius: BorderRadius.circular(10),
                          border: Border.all(color: AppTheme.secondaryBlue.withAlpha(60)),
                        ),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Row(
                              mainAxisAlignment: MainAxisAlignment.spaceBetween,
                              children: const [
                                Text('Kalkulator Harga & Margin (Manager)', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
                                Text('Rumus: Modal + Target Margin', style: TextStyle(fontSize: 10, color: AppTheme.textSecondary)),
                              ],
                            ),
                            const SizedBox(height: 10),
                            Row(
                              children: [
                                Expanded(
                                  flex: 3,
                                  child: TextField(
                                    controller: hargaBeliCtrl,
                                    keyboardType: TextInputType.number,
                                    onChanged: (_) => setDialogState(hitungHargaJualOtomatis),
                                    decoration: const InputDecoration(
                                      labelText: 'Harga Modal/HPP (Rp) *',
                                      hintText: '10000',
                                      filled: true,
                                      fillColor: Colors.white,
                                      border: OutlineInputBorder(),
                                    ),
                                  ),
                                ),
                                const SizedBox(width: 8),
                                Expanded(
                                  flex: 2,
                                  child: TextField(
                                    controller: marginPercentCtrl,
                                    keyboardType: TextInputType.number,
                                    onChanged: (_) => setDialogState(hitungHargaJualOtomatis),
                                    decoration: const InputDecoration(
                                      labelText: 'Margin %',
                                      hintText: '40',
                                      suffixText: '%',
                                      filled: true,
                                      fillColor: Colors.white,
                                      border: OutlineInputBorder(),
                                    ),
                                  ),
                                ),
                              ],
                            ),
                            const SizedBox(height: 10),
                            TextField(
                              controller: hargaJualCtrl,
                              keyboardType: TextInputType.number,
                              decoration: const InputDecoration(
                                labelText: 'Harga Jual ke Pelanggan (Rp) *',
                                hintText: '14000',
                                filled: true,
                                fillColor: Colors.white,
                                border: OutlineInputBorder(),
                                prefixIcon: Icon(Icons.sell_rounded, color: AppTheme.accentGreen),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ] else ...[
                      // JIKA LOGIN SEBAGAI KASIR BIASA:
                      Container(
                        padding: const EdgeInsets.all(12),
                        decoration: BoxDecoration(
                          color: const Color(0xFFFEF3C7),
                          borderRadius: BorderRadius.circular(10),
                          border: Border.all(color: const Color(0xFFFDE68A)),
                        ),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Row(
                              children: const [
                                Icon(Icons.info_outline_rounded, size: 16, color: Color(0xFFD97706)),
                                SizedBox(width: 6),
                                Expanded(
                                  child: Text(
                                    'Harga Modal dirahasiakan & telah ditentukan oleh Manager.',
                                    style: TextStyle(fontSize: 11, fontWeight: FontWeight.bold, color: Color(0xFFD97706)),
                                  ),
                                ),
                              ],
                            ),
                            const SizedBox(height: 8),
                            TextField(
                              controller: hargaJualCtrl,
                              keyboardType: TextInputType.number,
                              decoration: const InputDecoration(
                                labelText: 'Harga Jual Standar Menu (Rp) *',
                                hintText: '15000',
                                filled: true,
                                fillColor: Colors.white,
                                border: OutlineInputBorder(),
                                prefixIcon: Icon(Icons.sell_rounded, color: AppTheme.primaryBlue),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ],

                    const SizedBox(height: 14),
                    TextField(
                      controller: minStokCtrl,
                      keyboardType: TextInputType.number,
                      decoration: const InputDecoration(
                        labelText: 'Batas Stok Kritis Minimum',
                        hintText: '5',
                        border: OutlineInputBorder(),
                      ),
                    ),
                  ],
                ),
              ),
            ),
            actions: [
              TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Batal')),
              ElevatedButton(
                onPressed: () {
                  if (namaCtrl.text.trim().isEmpty || hargaJualCtrl.text.trim().isEmpty) {
                    ScaffoldMessenger.of(context).showSnackBar(
                      const SnackBar(content: Text('Nama barang dan harga jual wajib diisi!')),
                    );
                    return;
                  }

                  // Jika kasir menambah barang, harga modal diestimasi aman (65% harga jual) atau 0
                  final parsedJual = double.tryParse(hargaJualCtrl.text) ?? 0.0;
                  final double hargaBeli = isManagerOrOwner
                      ? (double.tryParse(hargaBeliCtrl.text) ?? (parsedJual * 0.65))
                      : (parsedJual * 0.65); // Estimasi HPP otomatis untuk kasir

                  final stok = int.tryParse(stokCtrl.text) ?? 10;
                  final minStok = int.tryParse(minStokCtrl.text) ?? 5;

                  final produkBaru = ProdukModel(
                    id: DateTime.now().millisecondsSinceEpoch,
                    unitId: activeUnitId,
                    nama: namaCtrl.text.trim(),
                    sku: skuCtrl.text.trim(),
                    hargaBeli: hargaBeli,
                    hargaJual: parsedJual,
                    stok: stok,
                    minStok: minStok,
                  );

                  context.read<ProdukProvider>().simpanProdukKeBackend(produkBaru);
                  Navigator.pop(ctx);

                  ScaffoldMessenger.of(context).showSnackBar(
                    SnackBar(
                      backgroundColor: AppTheme.primaryBlue,
                      content: Text('Produk "${produkBaru.nama}" berhasil didaftarkan ke PostgreSQL (Harga Jual: Rp ${parsedJual.round()})!'),
                    ),
                  );
                },
                child: const Text('Simpan Produk'),
              ),
            ],
          );
        },
      ),
    );
  }

  // =========================================================================
  // FITUR EDITABLE KASIR: EDIT ITEM, CUSTOM ITEM & ATUR PELANGGAN
  // =========================================================================

  // 1. DIALOG INPUT ITEM CUSTOM / AD-HOC (JASA, SEWA, ATAU BARANG MANUAL)
  void _showTambahItemCustomDialog(BuildContext context) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final namaCtrl = TextEditingController();
    final hargaCtrl = TextEditingController();
    final qtyCtrl = TextEditingController(text: '1');
    final durasiCtrl = TextEditingController(text: '1');
    final catatanCtrl = TextEditingController();

    ItemType selectedTipe = pos.modeOperasi == ModeOperasiKasir.rental
        ? ItemType.rental
        : pos.modeOperasi == ModeOperasiKasir.jasa
            ? ItemType.jasa
            : ItemType.barang;

    String selectedUnitDurasi = 'jam';

    showDialog(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (context, setModalState) {
          return AlertDialog(
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
            title: Row(
              children: const [
                Icon(Icons.edit_note_rounded, color: AppTheme.primaryBlue),
                SizedBox(width: 8),
                Text('Tambah Item Kasir Fleksibel', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
              ],
            ),
            content: SizedBox(
              width: 380,
              child: SingleChildScrollView(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Text('Tipe Item / Layanan:', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.textSecondary)),
                    const SizedBox(height: 6),
                    Row(
                      children: [
                        ChoiceChip(
                          label: const Text('📦 Barang/Retail'),
                          selected: selectedTipe == ItemType.barang,
                          onSelected: (_) => setModalState(() => selectedTipe = ItemType.barang),
                        ),
                        const SizedBox(width: 6),
                        ChoiceChip(
                          label: const Text('⏱️ Rental/Sewa'),
                          selected: selectedTipe == ItemType.rental,
                          onSelected: (_) => setModalState(() => selectedTipe = ItemType.rental),
                        ),
                        const SizedBox(width: 6),
                        ChoiceChip(
                          label: const Text('🛠️ Jasa/Servis'),
                          selected: selectedTipe == ItemType.jasa,
                          onSelected: (_) => setModalState(() => selectedTipe = ItemType.jasa),
                        ),
                      ],
                    ),
                    const SizedBox(height: 14),
                    TextField(
                      controller: namaCtrl,
                      decoration: InputDecoration(
                        labelText: selectedTipe == ItemType.rental
                            ? 'Nama Barang Sewa (misal: Kamera DSLR, PS5, Meja Biliar)'
                            : selectedTipe == ItemType.jasa
                                ? 'Nama Jasa (misal: Cuci Sepatu, Servis AC, Antar Barang)'
                                : 'Nama Barang / Produk',
                        border: const OutlineInputBorder(),
                      ),
                    ),
                    const SizedBox(height: 12),
                    Row(
                      children: [
                        Expanded(
                          child: TextField(
                            controller: hargaCtrl,
                            keyboardType: TextInputType.number,
                            decoration: InputDecoration(
                              labelText: selectedTipe == ItemType.rental
                                  ? 'Tarif Sewa (Rp)'
                                  : 'Harga Satuan (Rp)',
                              border: const OutlineInputBorder(),
                            ),
                          ),
                        ),
                        const SizedBox(width: 10),
                        SizedBox(
                          width: 90,
                          child: TextField(
                            controller: qtyCtrl,
                            keyboardType: TextInputType.number,
                            decoration: const InputDecoration(
                              labelText: 'Jumlah',
                              border: OutlineInputBorder(),
                            ),
                          ),
                        ),
                      ],
                    ),
                    if (selectedTipe == ItemType.rental) ...[
                      const SizedBox(height: 12),
                      Row(
                        children: [
                          Expanded(
                            child: TextField(
                              controller: durasiCtrl,
                              keyboardType: TextInputType.number,
                              decoration: const InputDecoration(
                                labelText: 'Lama / Durasi',
                                border: OutlineInputBorder(),
                              ),
                            ),
                          ),
                          const SizedBox(width: 10),
                          DropdownButton<String>(
                            value: selectedUnitDurasi,
                            items: const [
                              DropdownMenuItem(value: 'jam', child: Text('Jam')),
                              DropdownMenuItem(value: 'hari', child: Text('Hari')),
                              DropdownMenuItem(value: 'sesi', child: Text('Sesi / Round')),
                            ],
                            onChanged: (val) {
                              if (val != null) {
                                setModalState(() => selectedUnitDurasi = val);
                              }
                            },
                          ),
                        ],
                      ),
                    ],
                    const SizedBox(height: 12),
                    TextField(
                      controller: catatanCtrl,
                      decoration: const InputDecoration(
                        labelText: 'Catatan Khusus (misal: No Plat / Seri / No Meja)',
                        border: OutlineInputBorder(),
                      ),
                    ),
                  ],
                ),
              ),
            ),
            actions: [
              TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Batal')),
              ElevatedButton(
                style: ElevatedButton.styleFrom(backgroundColor: AppTheme.primaryBlue),
                onPressed: () {
                  final nama = namaCtrl.text.trim();
                  final harga = double.tryParse(hargaCtrl.text) ?? 0.0;
                  final qty = int.tryParse(qtyCtrl.text) ?? 1;
                  final durasi = int.tryParse(durasiCtrl.text) ?? 1;

                  if (nama.isEmpty || harga <= 0) {
                    ScaffoldMessenger.of(context).showSnackBar(
                      const SnackBar(content: Text('Nama dan harga valid wajib diisi!')),
                    );
                    return;
                  }

                  pos.tambahItemKustom(
                    nama: nama,
                    harga: harga,
                    kuantitas: qty,
                    tipe: selectedTipe,
                    durasi: durasi,
                    unitDurasi: selectedUnitDurasi,
                    catatan: catatanCtrl.text.trim(),
                  );

                  Navigator.pop(ctx);
                  ScaffoldMessenger.of(context).showSnackBar(
                    SnackBar(
                      backgroundColor: AppTheme.accentGreen,
                      content: Text('Item "$nama" (${selectedTipe.name.toUpperCase()}) ditambahkan ke keranjang!'),
                    ),
                  );
                },
                child: const Text('Tambahkan ke Kasir'),
              ),
            ],
          );
        },
      ),
    );
  }

  // 2. DIALOG EDIT DETAIL ITEM DI KERANJANG (HARGA, NAMA, DISKON ITEM, DURASI, CATATAN)
  void _showEditCartItemDialog(BuildContext context, CartItem item) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final namaCtrl = TextEditingController(text: item.customNama);
    final hargaCtrl = TextEditingController(text: item.customHarga.round().toString());
    final qtyCtrl = TextEditingController(text: item.kuantitas.toString());
    final durasiCtrl = TextEditingController(text: item.durasiSewa.toString());
    final catatanCtrl = TextEditingController(text: item.catatan);
    final diskonItemCtrl = TextEditingController(
      text: item.diskonNominal > 0 ? item.diskonNominal.round().toString() : '0',
    );

    ItemType curTipe = item.tipe;
    String curUnitDurasi = item.unitDurasi;

    showDialog(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (context, setModalState) {
          return AlertDialog(
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
            title: Row(
              children: const [
                Icon(Icons.tune_rounded, color: AppTheme.primaryBlue),
                SizedBox(width: 8),
                Text('Modifikasi Item Kasir', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
              ],
            ),
            content: SizedBox(
              width: 380,
              child: SingleChildScrollView(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Text('Model Transaksi Item Ini:', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.textSecondary)),
                    const SizedBox(height: 6),
                    Row(
                      children: [
                        ChoiceChip(
                          label: const Text('📦 Barang'),
                          selected: curTipe == ItemType.barang,
                          onSelected: (_) => setModalState(() => curTipe = ItemType.barang),
                        ),
                        const SizedBox(width: 6),
                        ChoiceChip(
                          label: const Text('⏱️ Sewa'),
                          selected: curTipe == ItemType.rental,
                          onSelected: (_) => setModalState(() => curTipe = ItemType.rental),
                        ),
                        const SizedBox(width: 6),
                        ChoiceChip(
                          label: const Text('🛠️ Jasa'),
                          selected: curTipe == ItemType.jasa,
                          onSelected: (_) => setModalState(() => curTipe = ItemType.jasa),
                        ),
                      ],
                    ),
                    const SizedBox(height: 12),
                    TextField(
                      controller: namaCtrl,
                      decoration: const InputDecoration(
                        labelText: 'Label / Nama Item',
                        border: OutlineInputBorder(),
                      ),
                    ),
                    const SizedBox(height: 12),
                    Row(
                      children: [
                        Expanded(
                          child: TextField(
                            controller: hargaCtrl,
                            keyboardType: TextInputType.number,
                            decoration: InputDecoration(
                              labelText: curTipe == ItemType.rental ? 'Tarif Sewa (Rp)' : 'Harga Satuan (Rp)',
                              border: const OutlineInputBorder(),
                            ),
                          ),
                        ),
                        const SizedBox(width: 10),
                        SizedBox(
                          width: 80,
                          child: TextField(
                            controller: qtyCtrl,
                            keyboardType: TextInputType.number,
                            decoration: const InputDecoration(
                              labelText: 'Qty',
                              border: OutlineInputBorder(),
                            ),
                          ),
                        ),
                      ],
                    ),
                    if (curTipe == ItemType.rental) ...[
                      const SizedBox(height: 12),
                      Row(
                        children: [
                          Expanded(
                            child: TextField(
                              controller: durasiCtrl,
                              keyboardType: TextInputType.number,
                              decoration: const InputDecoration(
                                labelText: 'Lama Sewa',
                                border: OutlineInputBorder(),
                              ),
                            ),
                          ),
                          const SizedBox(width: 10),
                          DropdownButton<String>(
                            value: curUnitDurasi,
                            items: const [
                              DropdownMenuItem(value: 'jam', child: Text('Jam')),
                              DropdownMenuItem(value: 'hari', child: Text('Hari')),
                              DropdownMenuItem(value: 'sesi', child: Text('Sesi')),
                            ],
                            onChanged: (val) {
                              if (val != null) {
                                setModalState(() => curUnitDurasi = val);
                              }
                            },
                          ),
                        ],
                      ),
                    ],
                    const SizedBox(height: 12),
                    TextField(
                      controller: diskonItemCtrl,
                      keyboardType: TextInputType.number,
                      decoration: const InputDecoration(
                        labelText: 'Potongan / Diskon Spesial Item (Rp)',
                        border: OutlineInputBorder(),
                        prefixIcon: Icon(Icons.discount_outlined, color: Color(0xFFDC2626)),
                      ),
                    ),
                    const SizedBox(height: 12),
                    TextField(
                      controller: catatanCtrl,
                      decoration: const InputDecoration(
                        labelText: 'Catatan Spesifik (No Meja, Keterangan, dll)',
                        border: OutlineInputBorder(),
                      ),
                    ),
                  ],
                ),
              ),
            ),
            actions: [
              TextButton.icon(
                style: TextButton.styleFrom(foregroundColor: const Color(0xFFDC2626)),
                icon: const Icon(Icons.delete_outline_rounded, size: 16),
                label: const Text('Hapus Item'),
                onPressed: () {
                  pos.hapusItemKeranjang(item.id);
                  Navigator.pop(ctx);
                },
              ),
              TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Batal')),
              ElevatedButton(
                onPressed: () {
                  final newNama = namaCtrl.text.trim();
                  final newHarga = double.tryParse(hargaCtrl.text) ?? item.customHarga;
                  final newQty = int.tryParse(qtyCtrl.text) ?? item.kuantitas;
                  final newDurasi = int.tryParse(durasiCtrl.text) ?? item.durasiSewa;
                  final newDiskon = double.tryParse(diskonItemCtrl.text) ?? 0.0;

                  pos.updateCartItem(
                    item.id,
                    nama: newNama.isNotEmpty ? newNama : item.customNama,
                    harga: newHarga,
                    kuantitas: newQty,
                    tipe: curTipe,
                    durasiSewa: newDurasi,
                    unitDurasi: curUnitDurasi,
                    catatan: catatanCtrl.text.trim(),
                    diskonNominal: newDiskon,
                  );

                  Navigator.pop(ctx);
                },
                child: const Text('Simpan Perubahan'),
              ),
            ],
          );
        },
      ),
    );
  }

  // 3. DIALOG ATUR NAMA PELANGGAN & CATATAN NOTA ORDER
  void _showAturPelangganModal(BuildContext context) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final custCtrl = TextEditingController(text: pos.namaPelanggan);
    final noteCtrl = TextEditingController(text: pos.catatanTransaksi);

    showDialog(
      context: context,
      builder: (ctx) => AlertDialog(
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        title: Row(
          children: const [
            Icon(Icons.person_pin_rounded, color: AppTheme.primaryBlue),
            SizedBox(width: 8),
            Text('Informasi Pelanggan & Meja', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
          ],
        ),
        content: SizedBox(
          width: 340,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              TextField(
                controller: custCtrl,
                decoration: const InputDecoration(
                  labelText: 'Nama Pelanggan / Nomor HP',
                  hintText: 'Bpk. Budi / 08123...',
                  border: OutlineInputBorder(),
                  prefixIcon: Icon(Icons.person_outline),
                ),
              ),
              const SizedBox(height: 12),
              TextField(
                controller: noteCtrl,
                decoration: const InputDecoration(
                  labelText: 'Nomor Meja / Kamar / Catatan Khusus',
                  hintText: 'Meja 05 / Rental Sepeda No. 2',
                  border: OutlineInputBorder(),
                  prefixIcon: Icon(Icons.notes_rounded),
                ),
              ),
            ],
          ),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Batal')),
          ElevatedButton(
            onPressed: () {
              pos.setPelanggan(custCtrl.text.trim());
              pos.setCatatanTransaksi(noteCtrl.text.trim());
              Navigator.pop(ctx);
            },
            child: const Text('Simpan'),
          ),
        ],
      ),
    );
  }

  // 4. MODAL PELACAK BARANG SEWA & STATUS JASA (LIFECYCLE TRACKING & RETURN)
  void _showPelacakRentalDanJasaModal(BuildContext context) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    pos.loadActiveOrders(pos.activeUnitId);

    showModalBottomSheet(
      context: context,
      isScrollControlled: true,
      backgroundColor: Colors.white,
      shape: const RoundedRectangleBorder(
        borderRadius: BorderRadius.vertical(top: Radius.circular(20)),
      ),
      builder: (ctx) {
        return Consumer<PosProvider>(
          builder: (context, posProv, _) {
            final orders = posProv.activeOrders;

            return SizedBox(
              height: MediaQuery.of(context).size.height * 0.85,
              child: Column(
                children: [
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 16),
                    decoration: const BoxDecoration(
                      border: Border(bottom: BorderSide(color: AppTheme.cardBorder)),
                    ),
                    child: Row(
                      mainAxisAlignment: MainAxisAlignment.spaceBetween,
                      children: [
                        Row(
                          children: [
                            const Icon(Icons.assignment_turned_in_rounded, color: AppTheme.primaryBlue),
                            const SizedBox(width: 10),
                            Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                const Text('Pelacak Sewa & Status Jasa', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
                                Text('Unit: ${posProv.activeUnitNama} • ${orders.length} pesanan berlangsung', style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                              ],
                            ),
                          ],
                        ),
                        IconButton(
                          tooltip: 'Segarkan data',
                          icon: const Icon(Icons.refresh_rounded, color: AppTheme.primaryBlue),
                          onPressed: () => posProv.loadActiveOrders(posProv.activeUnitId),
                        ),
                      ],
                    ),
                  ),
                  Expanded(
                    child: posProv.isLoadingOrders
                        ? const Center(child: CircularProgressIndicator())
                        : orders.isEmpty
                            ? Center(
                                child: Column(
                                  mainAxisSize: MainAxisSize.min,
                                  children: const [
                                    Icon(Icons.check_circle_outline_rounded, size: 48, color: AppTheme.accentGreen),
                                    SizedBox(height: 12),
                                    Text('Semua Layanan & Sewa Selesai', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
                                    SizedBox(height: 4),
                                    Text('Tidak ada barang yang sedang dipinjam atau jasa yang bertugas saat ini.', style: TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                                  ],
                                ),
                              )
                            : ListView.separated(
                                padding: const EdgeInsets.all(16),
                                itemCount: orders.length,
                                separatorBuilder: (_, __) => const SizedBox(height: 12),
                                itemBuilder: (context, index) {
                                  final o = orders[index];
                                  final orderId = o['id'] as int;
                                  final isRental = o['order_type'] == 'rental';
                                  final status = o['status'] as String? ?? 'active';
                                  final isOverdue = status == 'overdue';

                                  return Container(
                                    padding: const EdgeInsets.all(16),
                                    decoration: BoxDecoration(
                                      color: isOverdue ? const Color(0xFFFEF2F2) : Colors.white,
                                      borderRadius: BorderRadius.circular(14),
                                      border: Border.all(
                                        color: isOverdue ? const Color(0xFFFECACA) : AppTheme.cardBorder,
                                        width: isOverdue ? 1.5 : 1,
                                      ),
                                    ),
                                    child: Column(
                                      crossAxisAlignment: CrossAxisAlignment.start,
                                      children: [
                                        Row(
                                          mainAxisAlignment: MainAxisAlignment.spaceBetween,
                                          children: [
                                            Row(
                                              children: [
                                                Container(
                                                  padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                                                  decoration: BoxDecoration(
                                                    color: isRental ? const Color(0xFFFEF3C7) : const Color(0xFFE0E7FF),
                                                    borderRadius: BorderRadius.circular(6),
                                                  ),
                                                  child: Text(
                                                    isRental ? '⏱️ RENTAL SEWA' : '🛠️ LAYANAN JASA',
                                                    style: TextStyle(
                                                      fontSize: 11,
                                                      fontWeight: FontWeight.bold,
                                                      color: isRental ? const Color(0xFFD97706) : const Color(0xFF4338CA),
                                                    ),
                                                  ),
                                                ),
                                                const SizedBox(width: 8),
                                                Text(
                                                  'Order #${o['id']} (Trx #${o['trx_id']})',
                                                  style: const TextStyle(fontSize: 12, color: AppTheme.textMuted),
                                                ),
                                              ],
                                            ),
                                            // Status Badge
                                            Container(
                                              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
                                              decoration: BoxDecoration(
                                                color: isOverdue
                                                    ? const Color(0xFFDC2626)
                                                    : status == 'ready'
                                                        ? AppTheme.accentGreen
                                                        : status == 'in_progress'
                                                            ? AppTheme.primaryBlue
                                                            : const Color(0xFFF59E0B),
                                                borderRadius: BorderRadius.circular(6),
                                              ),
                                              child: Text(
                                                status.toUpperCase(),
                                                style: const TextStyle(fontSize: 11, fontWeight: FontWeight.bold, color: Colors.white),
                                              ),
                                            ),
                                          ],
                                        ),
                                        const SizedBox(height: 10),
                                        Text(
                                          o['item_name'] ?? 'Item',
                                          style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 15),
                                        ),
                                        const SizedBox(height: 4),
                                        Text(
                                          'Pelanggan: ${o['customer_name'] ?? '-'} • Durasi: ${o['duration']} ${o['duration_unit']}',
                                          style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary),
                                        ),
                                        const SizedBox(height: 4),
                                        Text(
                                          'Batas Waktu: ${o['expected_end_time']} ${isOverdue ? '(⚠️ MELEBIHI BATAS)' : ''}',
                                          style: TextStyle(
                                            fontSize: 12,
                                            fontWeight: isOverdue ? FontWeight.bold : FontWeight.normal,
                                            color: isOverdue ? const Color(0xFFDC2626) : AppTheme.textSecondary,
                                          ),
                                        ),
                                        if (o['notes'] != null && (o['notes'] as String).isNotEmpty)
                                          Padding(
                                            padding: const EdgeInsets.only(top: 4),
                                            child: Text('Catatan: ${o['notes']}', style: const TextStyle(fontSize: 11, color: AppTheme.textMuted, fontStyle: FontStyle.italic)),
                                          ),
                                        const Divider(height: 16),
                                        // Action buttons
                                        Row(
                                          mainAxisAlignment: MainAxisAlignment.end,
                                          children: [
                                            if (isRental) ...[
                                              ElevatedButton.icon(
                                                icon: const Icon(Icons.assignment_return_rounded, size: 16),
                                                label: const Text('Proses Pengembalian'),
                                                style: ElevatedButton.styleFrom(
                                                  backgroundColor: AppTheme.accentGreen,
                                                  foregroundColor: Colors.white,
                                                ),
                                                onPressed: () => _showDialogReturnRental(context, orderId, o['item_name'] ?? 'Barang', isOverdue),
                                              ),
                                            ] else ...[
                                              // Jasa Status Action (Antre -> Dikerjakan -> Siap -> Selesai)
                                              OutlinedButton(
                                                onPressed: () => posProv.updateServiceOrderStatus(orderId, 'in_progress'),
                                                child: const Text('Mulai Kerjakan'),
                                              ),
                                              const SizedBox(width: 8),
                                              ElevatedButton(
                                                style: ElevatedButton.styleFrom(backgroundColor: AppTheme.primaryBlue),
                                                onPressed: () => posProv.updateServiceOrderStatus(orderId, 'ready'),
                                                child: const Text('Siap Diambil'),
                                              ),
                                              const SizedBox(width: 8),
                                              ElevatedButton(
                                                style: ElevatedButton.styleFrom(backgroundColor: AppTheme.accentGreen),
                                                onPressed: () => posProv.updateServiceOrderStatus(orderId, 'completed'),
                                                child: const Text('Serahkan / Selesai'),
                                              ),
                                            ],
                                          ],
                                        ),
                                      ],
                                    ),
                                  );
                                },
                              ),
                  ),
                ],
              ),
            );
          },
        );
      },
    );
  }

  // DIALOG FORM RETURN RENTAL & DENDA
  void _showDialogReturnRental(BuildContext context, int orderId, String itemName, bool isOverdue) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final dendaCtrl = TextEditingController(text: isOverdue ? '25000' : '0');
    final catatanCtrl = TextEditingController(text: isOverdue ? 'Terlambat kembali' : 'Barang lengkap & baik');

    showDialog(
      context: context,
      builder: (ctx) => AlertDialog(
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        title: Row(
          children: const [
            Icon(Icons.assignment_return_rounded, color: AppTheme.accentGreen),
            SizedBox(width: 8),
            Text('Pengembalian Barang Sewa', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
          ],
        ),
        content: SizedBox(
          width: 340,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('Barang: $itemName', style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 14)),
              const SizedBox(height: 12),
              TextField(
                controller: dendaCtrl,
                keyboardType: TextInputType.number,
                decoration: const InputDecoration(
                  labelText: 'Denda / Biaya Kerusakan (Rp)',
                  hintText: '0',
                  border: OutlineInputBorder(),
                  prefixIcon: Icon(Icons.warning_amber_rounded, color: Color(0xFFDC2626)),
                ),
              ),
              const SizedBox(height: 12),
              TextField(
                controller: catatanCtrl,
                decoration: const InputDecoration(
                  labelText: 'Kondisi Fisik / Catatan Pengembalian',
                  border: OutlineInputBorder(),
                ),
              ),
            ],
          ),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Batal')),
          ElevatedButton(
            style: ElevatedButton.styleFrom(backgroundColor: AppTheme.accentGreen),
            onPressed: () async {
              final messenger = ScaffoldMessenger.of(context);
              final denda = double.tryParse(dendaCtrl.text) ?? 0.0;
              final ok = await pos.returnRentalOrder(
                orderId,
                penalty: denda,
                notes: catatanCtrl.text.trim(),
              );

              if (ctx.mounted) Navigator.pop(ctx);
              if (mounted) {
                messenger.showSnackBar(
                  SnackBar(
                    backgroundColor: ok ? AppTheme.accentGreen : const Color(0xFFDC2626),
                    content: Text(ok ? 'Barang sewa berhasil dikembalikan ke status siap pakai!' : 'Gagal memproses pengembalian sewa'),
                  ),
                );
              }
            },
            child: const Text('Konfirmasi Terima Barang'),
          ),
        ],
      ),
    );
  }
}
