import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:intl/intl.dart';
import 'package:provider/provider.dart';
import '../models/produk.dart';
import '../models/user_model.dart';
import '../providers/auth_provider.dart';
import '../providers/pos_provider.dart';
import '../providers/produk_provider.dart';
import '../providers/usaha_provider.dart';
import '../services/struk_service.dart';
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
  static const List<String> _durationUnitOptions = ['hari', 'jam', 'minggu', 'bulan', 'sesi'];

  String _resolveDurationUnit(String rawSatuan, {String fallback = 'hari'}) {
    final normalized = rawSatuan.trim().toLowerCase();
    if (_durationUnitOptions.contains(normalized)) {
      return normalized;
    }
    return fallback;
  }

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
    final isOwner = currentUser?.role == UserRole.owner;
    final posUnits = usahaProv
        .getDaftarUsahaForUser(
          currentUser?.unitAksesIds ?? const <int>[],
          isOwner,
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
    final isWidePosHeader = MediaQuery.sizeOf(context).width >= 1180;

    Widget buildUnitDropdown() {
      return Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 2),
        decoration: BoxDecoration(
          color: AppTheme.lightBlueBg,
          borderRadius: BorderRadius.circular(8),
          border: Border.all(color: AppTheme.secondaryBlue.withAlpha(50)),
        ),
        child: Builder(
          builder: (context) {
            final usahaProv = context.watch<UsahaProvider>();
            final currentUser = auth.currentUser;
            final isOwner = currentUser?.role == UserRole.owner;
            final unitAkses = currentUser?.unitAksesIds ?? const <int>[];
            final posUnits = usahaProv
                .getDaftarUsahaForUser(unitAkses, isOwner)
                .where((u) => u.hasPos)
                .toList();
            final safeValue = posUnits.any((u) => u.id == pos.activeUnitId)
                ? pos.activeUnitId
                : null;

            return DropdownButtonHideUnderline(
              child: DropdownButton<int>(
                value: safeValue,
                isExpanded: true,
                isDense: true,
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
      );
    }

    Widget buildModeDropdown() {
      return Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 2),
        decoration: BoxDecoration(
          color: AppTheme.lightBlueBg,
          borderRadius: BorderRadius.circular(8),
          border: Border.all(color: AppTheme.secondaryBlue.withAlpha(80)),
        ),
        child: DropdownButtonHideUnderline(
          child: DropdownButton<ModeOperasiKasir>(
            value: pos.modeOperasi,
            isExpanded: true,
            isDense: true,
            icon: const Icon(Icons.tune_rounded, size: 16, color: AppTheme.primaryBlue),
            items: const [
              DropdownMenuItem(
                value: ModeOperasiKasir.fleksibel,
                child: Text('⚙️ Fleksibel (Semua)', overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
              ),
              DropdownMenuItem(
                value: ModeOperasiKasir.retail,
                child: Text('🏪 Toko / Retail', overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
              ),
              DropdownMenuItem(
                value: ModeOperasiKasir.rental,
                child: Text('⏱️ Rental / Sewa', overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
              ),
              DropdownMenuItem(
                value: ModeOperasiKasir.jasa,
                child: Text('🛠️ Jasa / Servis', overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
              ),
            ],
            onChanged: (val) {
              if (val != null) {
                pos.setModeOperasi(val);
              }
            },
          ),
        ),
      );
    }

    void openQuickQris() {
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
    }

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
        title: isWidePosHeader
            ? Row(
                children: [
                  Flexible(
                    child: Text(
                      isKasir ? 'Kasir POS' : 'Mesin Kasir (POS)',
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(color: AppTheme.textPrimary, fontWeight: FontWeight.bold, fontSize: 18),
                    ),
                  ),
                  const SizedBox(width: 12),
                  SizedBox(width: 190, child: buildUnitDropdown()),
                ],
              )
            : Text(
                isKasir ? 'Kasir POS' : 'Mesin Kasir (POS)',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(color: AppTheme.textPrimary, fontWeight: FontWeight.bold, fontSize: 17),
              ),
        actions: isWidePosHeader
            ? [
                Center(child: SizedBox(width: 185, child: buildModeDropdown())),
                const SizedBox(width: 8),
                if (pos.activeUnitId > 0)
                  Padding(
                    padding: const EdgeInsets.only(right: 8),
                    child: Tooltip(
                      message: 'Buat Tagihan QRIS dengan Nominal Bebas',
                      child: OutlinedButton.icon(
                        onPressed: openQuickQris,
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
                Tooltip(
                  message: 'Pantau Barang Sedang Disewa & Jasa Bertugas',
                  child: ElevatedButton.icon(
                    onPressed: () => _showPelacakRentalDanJasaModal(context),
                    icon: const Icon(Icons.assignment_turned_in_rounded, size: 16),
                    label: Text(
                      pos.activeOrders.isNotEmpty
                          ? 'Sewa/Jasa (${pos.activeOrders.length})'
                          : 'Sewa/Jasa',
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
                const SizedBox(width: 6),
                IconButton(
                  tooltip: 'Tambah Item (Barang / Jasa / Rental)',
                  icon: const Icon(Icons.add_shopping_cart_rounded, color: AppTheme.accentGreen),
                  onPressed: () => _showTambahBarangDialog(context),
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
                    foregroundColor: Colors.white,
                    padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                  ),
                ),
                const SizedBox(width: 6),
                IconButton(
                  tooltip: 'Keluar / Logout Kasir',
                  icon: const Icon(Icons.logout_rounded, color: Color(0xFFEF4444)),
                  onPressed: () => _showLogoutConfirmation(context),
                ),
                const SizedBox(width: 8),
              ]
            : [
                if (pos.activeUnitId > 0)
                  IconButton(
                    tooltip: 'Tagih via QRIS',
                    visualDensity: VisualDensity.compact,
                    icon: const Icon(Icons.qr_code_2_rounded, color: AppTheme.accentGreen),
                    onPressed: openQuickQris,
                  ),
                IconButton(
                  tooltip: 'Status Sewa & Jasa',
                  visualDensity: VisualDensity.compact,
                  onPressed: () => _showPelacakRentalDanJasaModal(context),
                  icon: Badge(
                    isLabelVisible: pos.activeOrders.isNotEmpty,
                    backgroundColor: pos.activeOrders.any((o) => o['status'] == 'overdue')
                        ? const Color(0xFFDC2626)
                        : const Color(0xFF4F46E5),
                    label: Text('${pos.activeOrders.length}'),
                    child: const Icon(Icons.assignment_turned_in_rounded, color: Color(0xFF4F46E5)),
                  ),
                ),
                IconButton(
                  tooltip: 'Keluar / Logout',
                  visualDensity: VisualDensity.compact,
                  icon: const Icon(Icons.logout_rounded, color: Color(0xFFDC2626)),
                  onPressed: () => _showLogoutConfirmation(context),
                ),
                PopupMenuButton<String>(
                  tooltip: 'Menu Kasir Lainnya',
                  icon: const Icon(Icons.more_vert_rounded, color: AppTheme.textPrimary),
                  onSelected: (value) {
                    if (value == 'tambah') {
                      _showTambahBarangDialog(context);
                    } else if (value == 'shift') {
                      _showKasirDashboardModal(context);
                    } else if (value == 'tutup') {
                      _showTutupShiftDialog(context);
                    } else if (value == 'logout') {
                      _showLogoutConfirmation(context);
                    }
                  },
                  itemBuilder: (_) => const [
                    PopupMenuItem(
                      value: 'tambah',
                      child: ListTile(
                        dense: true,
                        contentPadding: EdgeInsets.zero,
                        leading: Icon(Icons.add_shopping_cart_rounded, color: AppTheme.accentGreen),
                        title: Text('Tambah Item'),
                      ),
                    ),
                    PopupMenuItem(
                      value: 'shift',
                      child: ListTile(
                        dense: true,
                        contentPadding: EdgeInsets.zero,
                        leading: Icon(Icons.pie_chart_outline_rounded, color: AppTheme.primaryBlue),
                        title: Text('Ringkasan Shift'),
                      ),
                    ),
                    PopupMenuItem(
                      value: 'tutup',
                      child: ListTile(
                        dense: true,
                        contentPadding: EdgeInsets.zero,
                        leading: Icon(Icons.lock_clock_rounded, color: Color(0xFFDC2626)),
                        title: Text('Tutup Shift'),
                      ),
                    ),
                    PopupMenuDivider(),
                    PopupMenuItem(
                      value: 'logout',
                      child: ListTile(
                        dense: true,
                        contentPadding: EdgeInsets.zero,
                        leading: Icon(Icons.logout_rounded, color: Color(0xFFDC2626)),
                        title: Text('Keluar / Logout', style: TextStyle(color: Color(0xFFDC2626))),
                      ),
                    ),
                  ],
                ),
              ],
      ),
      body: Column(
        children: [
          if (!isWidePosHeader)
            Container(
              padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
              decoration: const BoxDecoration(
                color: AppTheme.surfaceWhite,
                border: Border(bottom: BorderSide(color: AppTheme.cardBorder)),
              ),
              child: Row(
                children: [
                  Expanded(child: buildUnitDropdown()),
                  const SizedBox(width: 8),
                  Expanded(child: buildModeDropdown()),
                ],
              ),
            ),
          Expanded(
            child: isMobile ? _buildMobileView(context) : _buildDesktopView(context),
          ),
        ],
      ),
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
          padding: const EdgeInsets.fromLTRB(12, 10, 12, 8),
          child: _buildSearchBar(),
        ),
        Expanded(child: _buildProductCatalog()),
        Container(
          decoration: const BoxDecoration(
            color: AppTheme.surfaceWhite,
            border: Border(top: BorderSide(color: AppTheme.cardBorder)),
          ),
          child: SafeArea(
            top: false,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
              child: Row(
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(
                          pos.keranjang.isEmpty
                              ? 'Keranjang kosong'
                              : '${pos.keranjang.length} item dipilih',
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary),
                        ),
                        FittedBox(
                          fit: BoxFit.scaleDown,
                          alignment: Alignment.centerLeft,
                          child: Text(
                            currency.format(pos.grandTotal),
                            style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue),
                          ),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(width: 10),
                  ElevatedButton.icon(
                    onPressed: () => _showMobileCartBottomSheet(context),
                    icon: const Icon(Icons.shopping_cart_checkout_rounded, size: 18),
                    label: Text(pos.keranjang.isEmpty ? 'Keranjang' : 'Bayar (${pos.keranjang.length})'),
                    style: ElevatedButton.styleFrom(
                      padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _buildSearchBar() {
    final isCompact = ResponsiveLayout.isCompactPhone(context);
    return Row(
      children: [
        Expanded(
          child: TextField(
            controller: _searchCtrl,
            onChanged: (val) => context.read<ProdukProvider>().setSearchQuery(val),
            decoration: InputDecoration(
              hintText: isCompact ? 'Cari produk / SKU...' : 'Cari nama produk atau ketik SKU...',
              prefixIcon: const Icon(Icons.search_rounded, color: AppTheme.textSecondary),
              filled: true,
              fillColor: AppTheme.surfaceWhite,
              contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
              border: OutlineInputBorder(borderRadius: BorderRadius.circular(12), borderSide: const BorderSide(color: AppTheme.cardBorder)),
            ),
          ),
        ),
        const SizedBox(width: 8),
        IconButton.filledTonal(
          tooltip: 'Simulasi Scan Barcode Scanner',
          icon: const Icon(Icons.qr_code_scanner_rounded, color: AppTheme.primaryBlue),
          onPressed: () {
            final produkList = context.read<ProdukProvider>().daftarProduk;
            if (produkList.isNotEmpty) {
              context.read<PosProvider>().tambahKeKeranjang(produkList.first);
              ScaffoldMessenger.of(context).showSnackBar(
                SnackBar(content: Text('Barcode discan: ${produkList.first.nama}')),
              );
            }
          },
        ),
        const SizedBox(width: 8),
        isCompact
            ? IconButton.filled(
                tooltip: 'Tambah Item (Barang / Jasa / Rental)',
                style: IconButton.styleFrom(
                  backgroundColor: AppTheme.primaryBlue,
                  foregroundColor: Colors.white,
                  shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
                ),
                icon: const Icon(Icons.add_rounded),
                onPressed: () => _showTambahBarangDialog(context),
              )
            : ElevatedButton.icon(
                onPressed: () => _showTambahBarangDialog(context),
                icon: const Icon(Icons.add_rounded, size: 18),
                label: const Text('Tambah Item', style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold)),
                style: ElevatedButton.styleFrom(
                  backgroundColor: AppTheme.primaryBlue,
                  foregroundColor: Colors.white,
                  padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                  shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
                ),
              ),
      ],
    );
  }

  Widget _buildProductCatalog() {
    final pos = context.watch<PosProvider>();
    final allProduk = context.watch<ProdukProvider>().daftarProduk;
    final produkList = allProduk.where((item) {
      switch (pos.modeOperasi) {
        case ModeOperasiKasir.retail:
          return item.isBarang;
        case ModeOperasiKasir.jasa:
          return item.isJasa;
        case ModeOperasiKasir.rental:
          return item.isRental;
        case ModeOperasiKasir.fleksibel:
          return true;
      }
    }).toList();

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
              Text(
                allProduk.isEmpty
                    ? 'Katalog Kasir Masih Kosong'
                    : 'Belum Ada Item untuk Mode ${pos.modeOperasi.name.toUpperCase()}',
                style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 16),
              ),
              const SizedBox(height: 4),
              const Text(
                'Klik "Tambah Item" untuk menambahkan Barang, Jasa, atau Rental dengan form yang menyesuaikan otomatis.',
                textAlign: TextAlign.center,
                style: TextStyle(fontSize: 12, color: AppTheme.textSecondary),
              ),
              const SizedBox(height: 14),
              ElevatedButton.icon(
                onPressed: () => _showTambahBarangDialog(context),
                icon: const Icon(Icons.add_rounded, size: 16),
                label: const Text('Tambah Item Sekarang'),
              ),
            ],
          ),
        ),
      );
    }

    final isMobileCatalog = ResponsiveLayout.isMobile(context);
    return GridView.builder(
      padding: EdgeInsets.symmetric(horizontal: isMobileCatalog ? 12 : 0, vertical: 4),
      gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
        maxCrossAxisExtent: 220,
        mainAxisExtent: 186,
        crossAxisSpacing: 12,
        mainAxisSpacing: 12,
      ),
      itemCount: produkList.length,
      itemBuilder: (context, index) {
        final item = produkList[index];
        final isJasa = item.isJasa;
        final isRental = item.isRental;
        final badgeBg = isJasa
            ? const Color(0xFFE0E7FF)
            : isRental
                ? const Color(0xFFFEF3C7)
                : AppTheme.lightBlueBg;
        final badgeFg = isJasa
            ? const Color(0xFF4338CA)
            : isRental
                ? const Color(0xFFD97706)
                : AppTheme.primaryBlue;
        final iconData = isJasa
            ? Icons.build_circle_outlined
            : isRental
                ? Icons.timer_outlined
                : Icons.inventory_2_rounded;

        return InkWell(
          borderRadius: BorderRadius.circular(14),
          onTap: () {
            if (isJasa) {
              context.read<PosProvider>().tambahKeKeranjang(
                    item,
                    tipe: ItemType.jasa,
                    unitDurasi: _resolveDurationUnit(item.satuan, fallback: 'hari'),
                  );
            } else if (isRental) {
              context.read<PosProvider>().tambahKeKeranjang(
                    item,
                    tipe: ItemType.rental,
                    unitDurasi: _resolveDurationUnit(item.satuan, fallback: 'hari'),
                  );
            } else {
              context.read<PosProvider>().tambahKeKeranjang(
                    item,
                    tipe: ItemType.barang,
                  );
            }
          },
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
                      backgroundColor: badgeBg,
                      child: Icon(iconData, size: 16, color: badgeFg),
                    ),
                    if (isJasa)
                      Container(
                        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                        decoration: BoxDecoration(
                          color: badgeBg,
                          borderRadius: BorderRadius.circular(6),
                        ),
                        child: Text(
                          'Jasa',
                          style: TextStyle(fontSize: 10, color: badgeFg, fontWeight: FontWeight.bold),
                        ),
                      )
                    else
                      Flexible(
                        child: Text(
                          isRental ? 'Unit: ${item.stok}' : 'Stok: ${item.stok}',
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 11,
                            color: item.isStokKritis ? const Color(0xFFDC2626) : AppTheme.textSecondary,
                            fontWeight: FontWeight.bold,
                          ),
                        ),
                      ),
                  ],
                ),
                Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(item.nama, maxLines: 2, overflow: TextOverflow.ellipsis, style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 13)),
                    const SizedBox(height: 2),
                    Text(item.sku, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 11, color: AppTheme.textMuted)),
                  ],
                ),
                Text(
                  isRental
                      ? '${currency.format(item.hargaJual)} / ${item.satuan}'
                      : currency.format(item.hargaJual),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(fontSize: 14, fontWeight: FontWeight.w800, color: badgeFg),
                ),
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
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Text('Pesanan Pelanggan', maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
                    Text(
                      'Mode: ${pos.modeOperasi.name.toUpperCase()}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontSize: 11, color: AppTheme.primaryBlue, fontWeight: FontWeight.bold),
                    ),
                  ],
                ),
              ),
              Row(
                mainAxisSize: MainAxisSize.min,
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
                ? const Center(child: Text('Keranjang kosong. Klik item di katalog sebelah kiri atau klik "+ Tambah Item".', textAlign: TextAlign.center, style: TextStyle(color: AppTheme.textMuted)))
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
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Row(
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
                                          c.supportsDuration
                                              ? '${currency.format(c.customHarga)}/${c.unitDurasi} × ${c.kuantitas} ${c.tipe == ItemType.rental ? 'unit' : 'jasa'} × ${c.durasiSewa} ${c.unitDurasi}'
                                              : currency.format(c.customHarga),
                                          style: const TextStyle(fontSize: 11.5, color: AppTheme.textSecondary),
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
                                    mainAxisSize: MainAxisSize.min,
                                    children: [
                                      IconButton(
                                        tooltip: c.tipe == ItemType.rental
                                            ? 'Kurangi jumlah unit'
                                            : c.tipe == ItemType.jasa
                                                ? 'Kurangi jumlah jasa'
                                                : 'Kurangi jumlah',
                                        visualDensity: VisualDensity.compact,
                                        constraints: const BoxConstraints(minWidth: 28, minHeight: 28),
                                        padding: EdgeInsets.zero,
                                        icon: const Icon(Icons.remove_circle_outline, size: 18, color: AppTheme.textSecondary),
                                        onPressed: () => pos.ubahKuantitasById(c.id, -1),
                                      ),
                                      Padding(
                                        padding: const EdgeInsets.symmetric(horizontal: 4),
                                        child: Text('${c.kuantitas}', style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 13)),
                                      ),
                                      IconButton(
                                        tooltip: c.tipe == ItemType.rental
                                            ? 'Tambah jumlah unit'
                                            : c.tipe == ItemType.jasa
                                                ? 'Tambah jumlah jasa'
                                                : 'Tambah jumlah',
                                        visualDensity: VisualDensity.compact,
                                        constraints: const BoxConstraints(minWidth: 28, minHeight: 28),
                                        padding: EdgeInsets.zero,
                                        icon: const Icon(Icons.add_circle_outline, size: 18, color: AppTheme.primaryBlue),
                                        onPressed: () => pos.ubahKuantitasById(c.id, 1),
                                      ),
                                    ],
                                  ),
                                  const SizedBox(width: 6),
                                  ConstrainedBox(
                                    constraints: const BoxConstraints(maxWidth: 92),
                                    child: Text(
                                      currency.format(c.subtotal),
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      textAlign: TextAlign.right,
                                      style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 12),
                                    ),
                                  ),
                                ],
                              ),
                              if (c.supportsDuration) ...[
                                const SizedBox(height: 6),
                                Container(
                                  width: double.infinity,
                                  padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                                  decoration: BoxDecoration(
                                    color: c.tipe == ItemType.rental
                                        ? const Color(0xFFFFFBEB)
                                        : const Color(0xFFEEF2FF),
                                    borderRadius: BorderRadius.circular(8),
                                    border: Border.all(
                                      color: c.tipe == ItemType.rental
                                          ? const Color(0xFFFDE68A)
                                          : const Color(0xFFC7D2FE),
                                    ),
                                  ),
                                  child: Wrap(
                                    alignment: WrapAlignment.spaceBetween,
                                    crossAxisAlignment: WrapCrossAlignment.center,
                                    spacing: 8,
                                    runSpacing: 4,
                                    children: [
                                      Text(
                                        c.tipe == ItemType.rental ? 'Lama Sewa:' : 'Durasi Jasa:',
                                        style: TextStyle(
                                          fontSize: 11,
                                          fontWeight: FontWeight.w600,
                                          color: c.tipe == ItemType.rental
                                              ? const Color(0xFF92400E)
                                              : const Color(0xFF3730A3),
                                        ),
                                      ),
                                      Row(
                                        mainAxisSize: MainAxisSize.min,
                                        children: [
                                          IconButton(
                                            tooltip: 'Kurangi durasi',
                                            visualDensity: VisualDensity.compact,
                                            constraints: const BoxConstraints(minWidth: 26, minHeight: 26),
                                            padding: EdgeInsets.zero,
                                            icon: const Icon(Icons.remove_circle_outline, size: 16, color: AppTheme.textSecondary),
                                            onPressed: c.durasiSewa > 1
                                                ? () => pos.ubahDurasiById(c.id, -1)
                                                : null,
                                          ),
                                          Padding(
                                            padding: const EdgeInsets.symmetric(horizontal: 4),
                                            child: Text(
                                              '${c.durasiSewa}',
                                              style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 12),
                                            ),
                                          ),
                                          IconButton(
                                            tooltip: 'Tambah durasi',
                                            visualDensity: VisualDensity.compact,
                                            constraints: const BoxConstraints(minWidth: 26, minHeight: 26),
                                            padding: EdgeInsets.zero,
                                            icon: Icon(
                                              Icons.add_circle_outline,
                                              size: 16,
                                              color: c.tipe == ItemType.rental
                                                  ? const Color(0xFFD97706)
                                                  : const Color(0xFF4338CA),
                                            ),
                                            onPressed: () => pos.ubahDurasiById(c.id, 1),
                                          ),
                                          const SizedBox(width: 4),
                                          DropdownButtonHideUnderline(
                                            child: DropdownButton<String>(
                                              isDense: true,
                                              value: _resolveDurationUnit(c.unitDurasi),
                                              style: const TextStyle(
                                                fontSize: 11.5,
                                                fontWeight: FontWeight.w600,
                                                color: AppTheme.textPrimary,
                                              ),
                                              items: _durationUnitOptions
                                                  .map((u) => DropdownMenuItem<String>(
                                                        value: u,
                                                        child: Text(u[0].toUpperCase() + u.substring(1)),
                                                      ))
                                                  .toList(),
                                              onChanged: (val) {
                                                if (val != null) {
                                                  pos.setUnitDurasiById(c.id, val);
                                                }
                                              },
                                            ),
                                          ),
                                        ],
                                      ),
                                    ],
                                  ),
                                ),
                              ],
                            ],
                          ),
                        ),
                      );
                    },
                  ),
          ),
          const Divider(height: 20, color: AppTheme.cardBorder),
          // Diskon dan Metode Pembayaran
          Wrap(
            alignment: WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 8,
            runSpacing: 6,
            children: [
              const Text('Diskon Promo', style: TextStyle(fontSize: 13, color: AppTheme.textSecondary)),
              Wrap(
                spacing: 4,
                runSpacing: 4,
                children: [0, 5, 10].map((d) {
                  final isSelected = pos.diskonPersen == d.toDouble();
                  return ChoiceChip(
                    visualDensity: VisualDensity.compact,
                    label: Text('$d%'),
                    selected: isSelected,
                    selectedColor: AppTheme.lightBlueBg,
                    labelStyle: TextStyle(fontSize: 11, color: isSelected ? AppTheme.primaryBlue : AppTheme.textSecondary, fontWeight: FontWeight.bold),
                    onSelected: (_) => pos.setDiskon(d.toDouble()),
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
              const Flexible(
                child: Text('Total Pembayaran', overflow: TextOverflow.ellipsis, style: TextStyle(fontWeight: FontWeight.bold, fontSize: 15)),
              ),
              const SizedBox(width: 8),
              Flexible(
                child: FittedBox(
                  fit: BoxFit.scaleDown,
                  alignment: Alignment.centerRight,
                  child: Text(currency.format(pos.grandTotal), style: const TextStyle(fontWeight: FontWeight.w900, fontSize: 18, color: AppTheme.primaryBlue)),
                ),
              ),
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
      builder: (ctx) => SafeArea(
        top: false,
        child: SizedBox(
          height: MediaQuery.sizeOf(ctx).height * 0.86,
          child: _buildCartPanel(ctx),
        ),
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
    final messenger = ScaffoldMessenger.of(context);
    final produkProv = Provider.of<ProdukProvider>(context, listen: false);
    final waCtrl = TextEditingController();
    final itemsSnapshot = List<CartItem>.from(pos.keranjang);
    final subtotalSnapshot = pos.subtotal;
    final diskonPersenSnapshot = pos.diskonPersen;
    final nominalDiskonSnapshot = pos.nominalDiskon;
    final total = pos.grandTotal;
    final metodeSnapshot = pos.metodeBayarLabel;
    final unitNamaSnapshot = pos.activeUnitNama;
    final pelangganSnapshot = pos.namaPelanggan;

    String buildStrukText() => StrukService.formatStrukPos(
          unitNama: unitNamaSnapshot,
          items: itemsSnapshot,
          subtotal: subtotalSnapshot,
          diskonPersen: diskonPersenSnapshot,
          nominalDiskon: nominalDiskonSnapshot,
          total: total,
          metodeBayar: metodeSnapshot,
          namaPelanggan: pelangganSnapshot,
        );

    bool isSubmitting = false;
    String? waError;

    showDialog(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (dialogCtx, setDialogState) => AlertDialog(
          insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
          title: const Row(
            children: [
              Icon(Icons.receipt_long_rounded, color: AppTheme.accentGreen),
              SizedBox(width: 8),
              Expanded(
                child: Text(
                  'Konfirmasi & Struk Pembayaran',
                  style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16),
                ),
              ),
            ],
          ),
          content: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 390),
            child: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Center(
                    child: Column(
                      children: [
                        Text(unitNamaSnapshot.isNotEmpty ? unitNamaSnapshot.toUpperCase() : 'MULTI USAHA POS', style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 15)),
                        Text('Sistem Kasir Serbaguna • Mode: ${pos.modeOperasi.name.toUpperCase()}', style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary)),
                      ],
                    ),
                  ),
                  if (pelangganSnapshot.isNotEmpty) ...[
                    const SizedBox(height: 8),
                    Text('Pelanggan: $pelangganSnapshot', style: const TextStyle(fontSize: 12, fontWeight: FontWeight.bold)),
                  ],
                  const Divider(height: 20),
                  // Daftar item belanja
                  ...itemsSnapshot.map((item) {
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
                                if (item.supportsDuration)
                                  Text(
                                    'Jml: ${item.kuantitas} | Durasi: ${item.durasiSewa} ${item.unitDurasi} @ ${currency.format(item.customHarga)}',
                                    style: const TextStyle(fontSize: 10, color: AppTheme.textMuted),
                                  ),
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
                      Text(currency.format(subtotalSnapshot), style: const TextStyle(fontSize: 12)),
                    ],
                  ),
                  if (diskonPersenSnapshot > 0) ...[
                    const SizedBox(height: 4),
                    Row(
                      mainAxisAlignment: MainAxisAlignment.spaceBetween,
                      children: [
                        Text('Diskon Global (${diskonPersenSnapshot.toInt()}%)', style: const TextStyle(fontSize: 12, color: Color(0xFFDC2626))),
                        Text('- ${currency.format(nominalDiskonSnapshot)}', style: const TextStyle(fontSize: 12, color: Color(0xFFDC2626), fontWeight: FontWeight.bold)),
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
                      Text(metodeSnapshot, style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 12)),
                    ],
                  ),
                  const Divider(height: 20),
                  const Text(
                    'Kirim Struk ke WhatsApp (Opsional)',
                    style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold),
                  ),
                  const SizedBox(height: 6),
                  TextField(
                    controller: waCtrl,
                    keyboardType: TextInputType.phone,
                    enabled: !isSubmitting,
                    decoration: InputDecoration(
                      labelText: 'Nomor WhatsApp Pelanggan',
                      hintText: '08123456789 (kosongkan untuk pilih kontak WA)',
                      prefixIcon: const Icon(Icons.phone_outlined, size: 18),
                      errorText: waError,
                      border: OutlineInputBorder(borderRadius: BorderRadius.circular(10)),
                      isDense: true,
                    ),
                    onChanged: (_) {
                      if (waError != null) {
                        setDialogState(() => waError = null);
                      }
                    },
                  ),
                  const SizedBox(height: 6),
                  Align(
                    alignment: Alignment.centerRight,
                    child: TextButton.icon(
                      onPressed: isSubmitting
                          ? null
                          : () async {
                              await Clipboard.setData(ClipboardData(text: buildStrukText()));
                              messenger.showSnackBar(
                                const SnackBar(content: Text('Teks struk berhasil disalin ke clipboard.')),
                              );
                            },
                      icon: const Icon(Icons.copy_rounded, size: 14),
                      label: const Text('Salin Teks Struk', style: TextStyle(fontSize: 11)),
                    ),
                  ),
                ],
              ),
            ),
          ),
          actions: [
            TextButton(
              onPressed: isSubmitting ? null : () => Navigator.pop(ctx),
              child: const Text('Batal'),
            ),
            OutlinedButton.icon(
              onPressed: isSubmitting
                  ? null
                  : () async {
                      final rawWa = waCtrl.text.trim();
                      if (rawWa.isNotEmpty && StrukService.normalizeWaPhone(rawWa) == null) {
                        setDialogState(() => waError = 'Format nomor WA tidak valid (contoh: 08123456789).');
                        return;
                      }
                      setDialogState(() => isSubmitting = true);
                      final ok = await pos.checkoutAPI(
                        pos.activeUnitId,
                        metodeSnapshot,
                        keterangan: 'Order Kasir POS - Struk WhatsApp',
                      );
                      if (ok) {
                        pos.initShiftStatus(pos.activeUnitId);
                        pos.loadActiveOrders(pos.activeUnitId);
                        produkProv.fetchProdukFromApi(unitId: pos.activeUnitId);
                      }
                      if (ctx.mounted) Navigator.pop(ctx);
                      if (!ok) {
                        messenger.showSnackBar(
                          SnackBar(
                            backgroundColor: const Color(0xFFDC2626),
                            content: Text(pos.lastError ?? 'Gagal memproses transaksi.'),
                          ),
                        );
                        return;
                      }
                      final strukText = buildStrukText();
                      final launched = await StrukService.launchWhatsAppStruk(
                        rawPhone: rawWa.isEmpty ? null : rawWa,
                        text: strukText,
                      );
                      if (!launched) {
                        await Clipboard.setData(ClipboardData(text: strukText));
                      }
                      messenger.showSnackBar(
                        SnackBar(
                          backgroundColor: AppTheme.accentGreen,
                          content: Text(
                            launched
                                ? 'Transaksi tercatat! Membuka WhatsApp untuk mengirim struk...'
                                : 'Transaksi tercatat! WhatsApp tidak terbuka otomatis, teks struk sudah disalin ke clipboard.',
                          ),
                        ),
                      );
                    },
              icon: const Icon(Icons.chat_rounded, size: 16, color: AppTheme.accentGreen),
              label: const Text('Bayar & Kirim WA'),
            ),
            ElevatedButton.icon(
              onPressed: isSubmitting
                  ? null
                  : () async {
                      setDialogState(() => isSubmitting = true);
                      final ok = await pos.checkoutAPI(
                        pos.activeUnitId,
                        metodeSnapshot,
                        keterangan: 'Order Kasir POS',
                      );
                      if (ok) {
                        pos.initShiftStatus(pos.activeUnitId);
                        pos.loadActiveOrders(pos.activeUnitId);
                        produkProv.fetchProdukFromApi(unitId: pos.activeUnitId);
                      }
                      if (ctx.mounted) Navigator.pop(ctx);
                      messenger.showSnackBar(
                        SnackBar(
                          backgroundColor: ok ? AppTheme.accentGreen : const Color(0xFFDC2626),
                          content: Text(
                            ok
                                ? 'Transaksi berhasil dicatat ke database!'
                                : (pos.lastError ?? 'Gagal memproses transaksi.'),
                          ),
                        ),
                      );
                    },
              icon: const Icon(Icons.check_circle_outline_rounded, size: 16),
              label: const Text('Bayar & Simpan'),
            ),
          ],
        ),
      ),
    ).whenComplete(waCtrl.dispose);
  }

  // DIALOG BUKA SHIFT KASIR
  void _showBukaShiftDialog(BuildContext context) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final modalCtrl = TextEditingController(text: pos.modalAwal > 0 ? pos.modalAwal.round().toString() : '50000');

    showDialog(
      context: context,
      builder: (ctx) => AlertDialog(
        insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        title: const Row(
          children: [
            Icon(Icons.add_circle_outline_rounded, color: AppTheme.primaryBlue),
            SizedBox(width: 8),
            Expanded(child: Text('Buka Shift Kasir Baru', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16))),
          ],
        ),
        content: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 360),
          child: SingleChildScrollView(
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
        insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        title: const Row(
          children: [
            Icon(Icons.logout_rounded, color: Color(0xFFDC2626)),
            SizedBox(width: 8),
            Expanded(child: Text('Keluar Akun Kasir', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16))),
          ],
        ),
        content: SingleChildScrollView(
          child: Column(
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
                  child: const Row(
                    children: [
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
        decoration: const BoxDecoration(
          color: AppTheme.surfaceWhite,
          borderRadius: BorderRadius.vertical(top: Radius.circular(24)),
        ),
        child: SafeArea(
          top: false,
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(20),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    Expanded(
                      child: Row(
                        children: [
                          const CircleAvatar(
                            backgroundColor: AppTheme.lightBlueBg,
                            child: Icon(Icons.point_of_sale_rounded, color: AppTheme.primaryBlue),
                          ),
                          const SizedBox(width: 12),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                const Text(
                                  'Dashboard Shift Kasir',
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(fontSize: 17, fontWeight: FontWeight.bold, color: AppTheme.textPrimary),
                                ),
                                Text(
                                  'Petugas: ${auth.currentUser?.nama ?? "Kasir"} | Unit: ${pos.activeUnitNama}',
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                    IconButton(
                      icon: const Icon(Icons.close_rounded),
                      onPressed: () => Navigator.pop(ctx),
                    ),
                  ],
                ),
                const Divider(height: 24),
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
                    const SizedBox(width: 10),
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
                const SizedBox(height: 10),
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
                    const SizedBox(width: 10),
                    Expanded(
                      child: _buildMetricCard(
                        title: 'Penjualan Shift',
                        value: currency.format(pos.totalPenjualanShift),
                        subtitle: 'Tunai: ${currency.format(pos.totalPenjualanTunai)}',
                        icon: Icons.monetization_on_outlined,
                        color: const Color(0xFF059669),
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 14),
                Container(
                  width: double.infinity,
                  padding: const EdgeInsets.all(14),
                  decoration: BoxDecoration(
                    color: AppTheme.backgroundLight,
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: AppTheme.cardBorder),
                  ),
                  child: Wrap(
                    alignment: WrapAlignment.spaceBetween,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    spacing: 12,
                    runSpacing: 10,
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
                        style: ElevatedButton.styleFrom(backgroundColor: AppTheme.primaryBlue, foregroundColor: Colors.white),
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
                const SizedBox(height: 16),
                SizedBox(
                  width: double.infinity,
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
          ),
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
              Expanded(
                child: Text(title, maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: color)),
              ),
              const SizedBox(width: 4),
              Icon(icon, size: 18, color: color),
            ],
          ),
          const SizedBox(height: 8),
          FittedBox(
            fit: BoxFit.scaleDown,
            alignment: Alignment.centerLeft,
            child: Text(value, style: const TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: AppTheme.textPrimary)),
          ),
          const SizedBox(height: 4),
          Text(subtitle, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 10, color: AppTheme.textSecondary)),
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
            insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
            title: const Text('Rekap Tutup Shift Kasir', style: TextStyle(fontWeight: FontWeight.bold)),
            content: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 380),
              child: SingleChildScrollView(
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
                          Flexible(child: Text(selisih == 0 ? 'Status Kas: Sesuai' : 'Selisih Kas:', overflow: TextOverflow.ellipsis, style: TextStyle(fontWeight: FontWeight.bold, fontSize: 13, color: selisih == 0 ? AppTheme.accentGreen : const Color(0xFFDC2626)))),
                          const SizedBox(width: 8),
                          Text(currency.format(selisih), style: TextStyle(fontWeight: FontWeight.bold, fontSize: 14, color: selisih == 0 ? AppTheme.accentGreen : const Color(0xFFDC2626))),
                        ],
                      ),
                    ),
                  ],
                ),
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

    final pos = context.read<PosProvider>();
    final activeUnitId = pos.activeUnitId;
    final activeUnitNama = pos.activeUnitNama;

    ItemType selectedTipe = pos.modeOperasi == ModeOperasiKasir.rental
        ? ItemType.rental
        : pos.modeOperasi == ModeOperasiKasir.jasa
            ? ItemType.jasa
            : ItemType.barang;

    String defaultPrefixFor(ItemType tipe) {
      switch (tipe) {
        case ItemType.jasa:
          return 'JSA';
        case ItemType.rental:
          return 'RNT';
        case ItemType.barang:
          return 'PRD';
      }
    }

    List<String> satuanOptionsFor(ItemType tipe) {
      switch (tipe) {
        case ItemType.jasa:
          return const ['hari', 'jam', 'minggu', 'bulan', 'sesi', 'layanan', 'paket', 'kg'];
        case ItemType.rental:
          return const ['hari', 'jam', 'minggu', 'bulan', 'sesi'];
        case ItemType.barang:
          return const ['pcs', 'pack', 'box', 'botol', 'porsi', 'kg'];
      }
    }

    final suffixKode = DateTime.now().millisecondsSinceEpoch.toString().substring(8);
    final namaCtrl = TextEditingController();
    final skuCtrl = TextEditingController(text: '${defaultPrefixFor(selectedTipe)}-$suffixKode');
    final hargaBeliCtrl = TextEditingController();
    final hargaJualCtrl = TextEditingController();
    final marginPercentCtrl = TextEditingController(text: '40');
    final stokCtrl = TextEditingController(text: '10');
    final minStokCtrl = TextEditingController(text: '5');
    final qtyCtrl = TextEditingController(text: '1');
    final durasiCtrl = TextEditingController(text: '1');
    final catatanCtrl = TextEditingController();

    String selectedSatuan = satuanOptionsFor(selectedTipe).first;
    bool simpanKeKatalog = isManagerOrOwner;
    bool masukkanKeKeranjang = false;
    bool isSaving = false;

    showDialog<void>(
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

          void gantiTipe(ItemType tipeBaru) {
            if (selectedTipe == tipeBaru) return;
            final oldSku = skuCtrl.text.trim();
            final isAutoSku = oldSku.isEmpty ||
                oldSku.startsWith('PRD-') ||
                oldSku.startsWith('JSA-') ||
                oldSku.startsWith('RNT-');
            setDialogState(() {
              selectedTipe = tipeBaru;
              selectedSatuan = satuanOptionsFor(tipeBaru).first;
              if (isAutoSku) {
                skuCtrl.text = '${defaultPrefixFor(tipeBaru)}-$suffixKode';
              }
            });
          }

          final isBarang = selectedTipe == ItemType.barang;
          final isJasa = selectedTipe == ItemType.jasa;
          final isRental = selectedTipe == ItemType.rental;

          final accentColor = isJasa
              ? const Color(0xFF4338CA)
              : isRental
                  ? const Color(0xFFD97706)
                  : AppTheme.primaryBlue;
          final accentBg = isJasa
              ? const Color(0xFFE0E7FF)
              : isRental
                  ? const Color(0xFFFEF3C7)
                  : AppTheme.lightBlueBg;
          final iconData = isJasa
              ? Icons.build_circle_outlined
              : isRental
                  ? Icons.timer_outlined
                  : Icons.inventory_2_rounded;

          final tipeLabel = isJasa
              ? 'Jasa'
              : isRental
                  ? 'Rental'
                  : 'Barang';
          final satuanList = satuanOptionsFor(selectedTipe);
          if (!satuanList.contains(selectedSatuan)) {
            selectedSatuan = satuanList.first;
          }

          return AlertDialog(
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
            title: Row(
              children: [
                Container(
                  padding: const EdgeInsets.all(8),
                  decoration: BoxDecoration(
                    color: accentBg,
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: Icon(iconData, color: accentColor, size: 20),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      const Text(
                        'Tambah Item Kasir',
                        style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16),
                      ),
                      Text(
                        'Form sama untuk Barang, Jasa & Rental — field otomatis menyesuaikan ($userRoleLabel)',
                        style: const TextStyle(
                          fontSize: 11,
                          fontWeight: FontWeight.w500,
                          color: AppTheme.textSecondary,
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
            content: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 500),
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
                    const SizedBox(height: 14),

                    // 1. PEMILIH JENIS ITEM (SATU ALUR UNTUK BARANG / JASA / RENTAL)
                    const Text(
                      'Jenis Item:',
                      style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.textSecondary),
                    ),
                    const SizedBox(height: 6),
                    Wrap(
                      spacing: 8,
                      runSpacing: 6,
                      children: [
                        ChoiceChip(
                          label: const Text('📦 Barang'),
                          selected: isBarang,
                          selectedColor: AppTheme.lightBlueBg,
                          onSelected: isSaving ? null : (_) => gantiTipe(ItemType.barang),
                        ),
                        ChoiceChip(
                          label: const Text('🛠️ Jasa'),
                          selected: isJasa,
                          selectedColor: const Color(0xFFE0E7FF),
                          onSelected: isSaving ? null : (_) => gantiTipe(ItemType.jasa),
                        ),
                        ChoiceChip(
                          label: const Text('⏱️ Rental'),
                          selected: isRental,
                          selectedColor: const Color(0xFFFEF3C7),
                          onSelected: isSaving ? null : (_) => gantiTipe(ItemType.rental),
                        ),
                      ],
                    ),
                    const SizedBox(height: 14),

                    // 2. NAMA ITEM (WAJIB UNTUK SEMUA TIPE)
                    TextField(
                      controller: namaCtrl,
                      decoration: InputDecoration(
                        labelText: isJasa
                            ? 'Nama Layanan Jasa *'
                            : isRental
                                ? 'Nama Aset / Barang Sewa *'
                                : 'Nama Barang / Produk *',
                        hintText: isJasa
                            ? 'Contoh: Cuci Sepatu, Servis AC, Potong Rambut'
                            : isRental
                                ? 'Contoh: Kamera DSLR, PS5, Lapangan Futsal'
                                : 'Contoh: Es Kopi Susu Aren, Indomie Goreng',
                        border: const OutlineInputBorder(),
                      ),
                    ),
                    const SizedBox(height: 12),

                    // 3. KODE + SATUAN (SAAT SIMPAN KE KATALOG) ATAU SATUAN DURASI (RENTAL)
                    if (simpanKeKatalog) ...[
                      Row(
                        children: [
                          Expanded(
                            flex: 3,
                            child: TextField(
                              controller: skuCtrl,
                              decoration: InputDecoration(
                                labelText: isJasa
                                    ? 'Kode Jasa *'
                                    : isRental
                                        ? 'Kode Aset *'
                                        : 'Kode / SKU *',
                                border: const OutlineInputBorder(),
                              ),
                            ),
                          ),
                          const SizedBox(width: 10),
                          Expanded(
                            flex: 2,
                            child: DropdownButtonFormField<String>(
                              key: ValueKey('satuan_katalog_${selectedTipe.name}'),
                              isExpanded: true,
                              initialValue: selectedSatuan,
                              decoration: InputDecoration(
                                labelText: isRental ? 'Satuan Durasi' : 'Satuan',
                                border: const OutlineInputBorder(),
                              ),
                              items: satuanList
                                  .map(
                                    (s) => DropdownMenuItem<String>(
                                      value: s,
                                      child: Text(s, overflow: TextOverflow.ellipsis),
                                    ),
                                  )
                                  .toList(),
                              onChanged: isSaving
                                  ? null
                                  : (val) {
                                      if (val != null) {
                                        setDialogState(() => selectedSatuan = val);
                                      }
                                    },
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                    ],

                    // 4. STOK & BATAS STOK (HANYA BARANG & RENTAL SAAT SIMPAN KE KATALOG — JASA TIDAK BUTUH STOK)
                    if (simpanKeKatalog && !isJasa) ...[
                      Row(
                        children: [
                          Expanded(
                            child: TextField(
                              controller: stokCtrl,
                              keyboardType: TextInputType.number,
                              decoration: InputDecoration(
                                labelText: isRental ? 'Jumlah Unit Tersedia *' : 'Stok Awal *',
                                hintText: isRental ? '5' : '10',
                                border: const OutlineInputBorder(),
                              ),
                            ),
                          ),
                          const SizedBox(width: 10),
                          Expanded(
                            child: TextField(
                              controller: minStokCtrl,
                              keyboardType: TextInputType.number,
                              decoration: InputDecoration(
                                labelText: isRental ? 'Batas Min Unit' : 'Batas Stok Kritis',
                                hintText: isRental ? '1' : '5',
                                border: const OutlineInputBorder(),
                              ),
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                    ],

                    // 5. HARGA / TARIF (ADAPTIF SESUAI TIPE & ROLE)
                    if (isBarang && isManagerOrOwner && simpanKeKatalog) ...[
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
                            const Wrap(
                              spacing: 8,
                              runSpacing: 2,
                              children: [
                                Text(
                                  'Harga & Kalkulator Margin',
                                  style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue),
                                ),
                                Text(
                                  'Opsional isi HPP untuk hitung otomatis',
                                  style: TextStyle(fontSize: 10, color: AppTheme.textSecondary),
                                ),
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
                                      labelText: 'Harga Modal / HPP (Rp)',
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
                      TextField(
                        controller: hargaJualCtrl,
                        keyboardType: TextInputType.number,
                        decoration: InputDecoration(
                          labelText: isJasa
                              ? 'Tarif Jasa per $selectedSatuan (Rp) *'
                              : isRental
                                  ? 'Tarif Sewa per $selectedSatuan (Rp) *'
                                  : 'Harga Jual (Rp) *',
                          hintText: isJasa ? '25000' : isRental ? '50000' : '15000',
                          border: const OutlineInputBorder(),
                          prefixIcon: Icon(Icons.sell_rounded, color: accentColor),
                        ),
                      ),
                      if (isManagerOrOwner && simpanKeKatalog) ...[
                        const SizedBox(height: 10),
                        TextField(
                          controller: hargaBeliCtrl,
                          keyboardType: TextInputType.number,
                          decoration: InputDecoration(
                            labelText: isJasa
                                ? 'Estimasi Biaya / Modal Jasa (Rp, opsional)'
                                : 'Estimasi Biaya Operasional (Rp, opsional)',
                            hintText: '0',
                            border: const OutlineInputBorder(),
                          ),
                        ),
                      ],
                    ],

                    // 6. FIELD TRANSAKSI LANGSUNG (JIKA TIDAK SIMPAN KE KATALOG / TRANSAKSI SEKALI PAKAI)
                    if (!simpanKeKatalog) ...[
                      const SizedBox(height: 12),
                      Row(
                        children: [
                          Expanded(
                            child: TextField(
                              controller: qtyCtrl,
                              keyboardType: TextInputType.number,
                              decoration: InputDecoration(
                                labelText: isRental
                                    ? 'Jml Unit'
                                    : isJasa
                                        ? 'Jml Jasa'
                                        : 'Jumlah',
                                border: const OutlineInputBorder(),
                              ),
                            ),
                          ),
                          if (isRental || isJasa) ...[
                            const SizedBox(width: 10),
                            Expanded(
                              child: TextField(
                                controller: durasiCtrl,
                                keyboardType: TextInputType.number,
                                decoration: InputDecoration(
                                  labelText: isRental ? 'Lama Sewa' : 'Durasi Jasa',
                                  border: const OutlineInputBorder(),
                                ),
                              ),
                            ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: DropdownButtonFormField<String>(
                                key: ValueKey('satuan_adhoc_${selectedTipe.name}'),
                                isExpanded: true,
                                initialValue: _resolveDurationUnit(selectedSatuan),
                                decoration: const InputDecoration(
                                  labelText: 'Satuan Waktu',
                                  border: OutlineInputBorder(),
                                ),
                                items: _durationUnitOptions
                                    .map((s) => DropdownMenuItem<String>(value: s, child: Text(s, overflow: TextOverflow.ellipsis)))
                                    .toList(),
                                onChanged: isSaving
                                    ? null
                                    : (val) {
                                        if (val != null) {
                                          setDialogState(() => selectedSatuan = val);
                                        }
                                      },
                              ),
                            ),
                          ],
                        ],
                      ),
                      const SizedBox(height: 10),
                      TextField(
                        controller: catatanCtrl,
                        decoration: const InputDecoration(
                          labelText: 'Catatan Transaksi (opsional)',
                          hintText: 'Misal: No Plat / Warna / Request Pelanggan',
                          border: OutlineInputBorder(),
                        ),
                      ),
                    ],

                    const SizedBox(height: 14),

                    // 7. PILIHAN PENYIMPANAN (KATALOG PERMANEN VS KERANJANG TRANSAKSI INI SAJA)
                    if (isManagerOrOwner) ...[
                      Material(
                        color: const Color(0xFFF8FAFC),
                        shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(10),
                          side: const BorderSide(color: AppTheme.cardBorder),
                        ),
                        clipBehavior: Clip.antiAlias,
                        child: Column(
                          children: [
                            SwitchListTile(
                              dense: true,
                              value: simpanKeKatalog,
                              onChanged: isSaving
                                  ? null
                                  : (val) => setDialogState(() => simpanKeKatalog = val),
                              title: Text(
                                'Simpan $tipeLabel permanen ke katalog',
                                style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w600),
                              ),
                              subtitle: Text(
                                simpanKeKatalog
                                    ? 'Akan tampil terus di daftar kasir unit ini.'
                                    : 'Hanya masuk keranjang transaksi saat ini.',
                                style: const TextStyle(fontSize: 11),
                              ),
                            ),
                            if (simpanKeKatalog)
                              CheckboxListTile(
                                dense: true,
                                controlAffinity: ListTileControlAffinity.leading,
                                value: masukkanKeKeranjang,
                                onChanged: isSaving
                                    ? null
                                    : (val) => setDialogState(() => masukkanKeKeranjang = val ?? false),
                                title: const Text(
                                  'Sekaligus masukkan ke keranjang sekarang',
                                  style: TextStyle(fontSize: 12),
                                ),
                              ),
                          ],
                        ),
                      ),
                    ] else ...[
                      Container(
                        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
                        decoration: BoxDecoration(
                          color: const Color(0xFFFEF3C7),
                          borderRadius: BorderRadius.circular(8),
                          border: Border.all(color: const Color(0xFFFDE68A)),
                        ),
                        child: const Row(
                          children: [
                            Icon(Icons.info_outline_rounded, size: 16, color: Color(0xFFD97706)),
                            SizedBox(width: 8),
                            Expanded(
                              child: Text(
                                'Mode Kasir: Item langsung ditambahkan ke keranjang transaksi ini. Hubungi Manager/Owner untuk menyimpan permanen ke katalog.',
                                style: TextStyle(fontSize: 11, color: Color(0xFF92400E)),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ),
            actions: [
              TextButton(
                onPressed: isSaving ? null : () => Navigator.pop(ctx),
                child: const Text('Batal'),
              ),
              ElevatedButton.icon(
                icon: isSaving
                    ? const SizedBox(
                        width: 14,
                        height: 14,
                        child: CircularProgressIndicator(strokeWidth: 2, color: Colors.white),
                      )
                    : Icon(simpanKeKatalog ? Icons.save_rounded : Icons.add_shopping_cart_rounded, size: 18),
                style: ElevatedButton.styleFrom(backgroundColor: accentColor),
                onPressed: isSaving
                    ? null
                    : () async {
                        final nama = namaCtrl.text.trim();
                        final parsedJual = double.tryParse(hargaJualCtrl.text.trim()) ?? 0.0;
                        final messenger = ScaffoldMessenger.of(context);

                        if (nama.isEmpty || parsedJual <= 0) {
                          messenger.showSnackBar(
                            SnackBar(
                              content: Text('Nama $tipeLabel dan harga/tarif valid wajib diisi!'),
                            ),
                          );
                          return;
                        }

                        if (!simpanKeKatalog) {
                          final qty = int.tryParse(qtyCtrl.text.trim()) ?? 1;
                          final durasi = int.tryParse(durasiCtrl.text.trim()) ?? 1;
                          pos.tambahItemKustom(
                            nama: nama,
                            harga: parsedJual,
                            kuantitas: qty > 0 ? qty : 1,
                            tipe: selectedTipe,
                            durasi: durasi > 0 ? durasi : 1,
                            unitDurasi: (isRental || isJasa)
                                ? _resolveDurationUnit(selectedSatuan)
                                : selectedSatuan,
                            catatan: catatanCtrl.text.trim(),
                          );
                          Navigator.pop(ctx);
                          messenger.showSnackBar(
                            SnackBar(
                              backgroundColor: AppTheme.accentGreen,
                              content: Text('$tipeLabel "$nama" ditambahkan ke keranjang!'),
                            ),
                          );
                          return;
                        }

                        final sku = skuCtrl.text.trim().isEmpty
                            ? '${defaultPrefixFor(selectedTipe)}-$suffixKode'
                            : skuCtrl.text.trim();
                        final parsedBeli = double.tryParse(hargaBeliCtrl.text.trim());
                        final double hargaBeli = isBarang
                            ? (parsedBeli ?? (parsedJual * 0.65))
                            : (parsedBeli ?? 0.0);
                        final int stok = isJasa
                            ? 0
                            : (int.tryParse(stokCtrl.text.trim()) ?? (isRental ? 1 : 10));
                        final int minStok = isJasa
                            ? 0
                            : (int.tryParse(minStokCtrl.text.trim()) ?? (isRental ? 1 : 5));

                        final produkBaru = ProdukModel(
                          id: DateTime.now().millisecondsSinceEpoch,
                          unitId: activeUnitId,
                          nama: nama,
                          sku: sku,
                          hargaBeli: hargaBeli,
                          hargaJual: parsedJual,
                          stok: stok < 0 ? 0 : stok,
                          minStok: minStok < 0 ? 0 : minStok,
                          tipe: selectedTipe.name,
                          satuan: selectedSatuan,
                        );

                        final produkProv = context.read<ProdukProvider>();
                        setDialogState(() => isSaving = true);
                        final ok = await produkProv.simpanProdukKeBackend(produkBaru);
                        if (!dialogCtx.mounted) return;
                        setDialogState(() => isSaving = false);

                        if (!ok) {
                          messenger.showSnackBar(
                            SnackBar(
                              backgroundColor: const Color(0xFFDC2626),
                              content: Text(
                                produkProv.lastError ?? 'Gagal menyimpan $tipeLabel ke server.',
                              ),
                            ),
                          );
                          return;
                        }

                        final saved = produkProv.lastCreatedProduk ?? produkBaru;
                        if (masukkanKeKeranjang) {
                          pos.tambahKeKeranjang(
                            saved,
                            tipe: selectedTipe,
                            unitDurasi: (isRental || isJasa)
                                ? _resolveDurationUnit(saved.satuan, fallback: 'hari')
                                : 'jam',
                          );
                        }

                        Navigator.pop(ctx);
                        messenger.showSnackBar(
                          SnackBar(
                            backgroundColor: AppTheme.accentGreen,
                            content: Text(
                              masukkanKeKeranjang
                                  ? '$tipeLabel "${saved.nama}" tersimpan ke katalog & masuk keranjang!'
                                  : '$tipeLabel "${saved.nama}" berhasil disimpan ke katalog!',
                            ),
                          ),
                        );
                      },
                label: Text(
                  simpanKeKatalog ? 'Simpan $tipeLabel' : 'Masukkan ke Keranjang',
                ),
              ),
            ],
          );
        },
      ),
    ).whenComplete(() {
      namaCtrl.dispose();
      skuCtrl.dispose();
      hargaBeliCtrl.dispose();
      hargaJualCtrl.dispose();
      marginPercentCtrl.dispose();
      stokCtrl.dispose();
      minStokCtrl.dispose();
      qtyCtrl.dispose();
      durasiCtrl.dispose();
      catatanCtrl.dispose();
    });
  }

  // =========================================================================
  // FITUR EDITABLE KASIR: EDIT ITEM & ATUR PELANGGAN
  // =========================================================================

  // 2. DIALOG EDIT DETAIL ITEM DI KERANJANG (HARGA, NAMA, DISKON ITEM, DURASI, CATATAN)
  void _showEditCartItemDialog(BuildContext context, CartItem item) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final isCatalogItem = item.produk != null;
    final namaCtrl = TextEditingController(text: item.customNama);
    final hargaCtrl = TextEditingController(text: item.customHarga.round().toString());
    final qtyCtrl = TextEditingController(text: item.kuantitas.toString());
    final durasiCtrl = TextEditingController(text: item.durasiSewa.toString());
    final catatanCtrl = TextEditingController(text: item.catatan);
    final diskonItemCtrl = TextEditingController(
      text: item.diskonNominal > 0 ? item.diskonNominal.round().toString() : '0',
    );

    ItemType curTipe = item.tipe;
    String curUnitDurasi = _resolveDurationUnit(item.unitDurasi, fallback: 'hari');

    showDialog(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (context, setModalState) {
          return AlertDialog(
            insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
            title: const Row(
              children: [
                Icon(Icons.tune_rounded, color: AppTheme.primaryBlue),
                SizedBox(width: 8),
                Expanded(child: Text('Modifikasi Item Kasir', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16))),
              ],
            ),
            content: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 400),
              child: SingleChildScrollView(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Text('Model Transaksi Item Ini:', style: TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.textSecondary)),
                    const SizedBox(height: 6),
                    Wrap(
                      spacing: 6,
                      runSpacing: 6,
                      children: [
                        ChoiceChip(
                          label: const Text('📦 Barang'),
                          selected: curTipe == ItemType.barang,
                          onSelected: isCatalogItem
                              ? null
                              : (_) => setModalState(() => curTipe = ItemType.barang),
                        ),
                        ChoiceChip(
                          label: const Text('⏱️ Sewa'),
                          selected: curTipe == ItemType.rental,
                          onSelected: isCatalogItem
                              ? null
                              : (_) => setModalState(() => curTipe = ItemType.rental),
                        ),
                        ChoiceChip(
                          label: const Text('🛠️ Jasa'),
                          selected: curTipe == ItemType.jasa,
                          onSelected: isCatalogItem
                              ? null
                              : (_) => setModalState(() => curTipe = ItemType.jasa),
                        ),
                      ],
                    ),
                    if (isCatalogItem) ...[
                      const SizedBox(height: 6),
                      const Text(
                        'Tipe dan harga satuan item katalog mengikuti master database. Gunakan kolom diskon untuk potongan harga.',
                        style: TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                      ),
                    ],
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
                            readOnly: isCatalogItem,
                            keyboardType: TextInputType.number,
                            decoration: InputDecoration(
                              labelText: curTipe == ItemType.rental
                                  ? 'Tarif Sewa / $curUnitDurasi (Rp)'
                                  : curTipe == ItemType.jasa
                                      ? 'Tarif Jasa / $curUnitDurasi (Rp)'
                                      : 'Harga Satuan (Rp)',
                              border: const OutlineInputBorder(),
                              filled: isCatalogItem,
                              fillColor: isCatalogItem ? const Color(0xFFF1F5F9) : null,
                            ),
                          ),
                        ),
                        const SizedBox(width: 10),
                        SizedBox(
                          width: 96,
                          child: TextField(
                            controller: qtyCtrl,
                            keyboardType: TextInputType.number,
                            decoration: InputDecoration(
                              labelText: curTipe == ItemType.rental
                                  ? 'Jml Unit'
                                  : curTipe == ItemType.jasa
                                      ? 'Jml Jasa'
                                      : 'Qty',
                              border: const OutlineInputBorder(),
                            ),
                          ),
                        ),
                      ],
                    ),
                    if (curTipe == ItemType.rental || curTipe == ItemType.jasa) ...[
                      const SizedBox(height: 12),
                      Row(
                        children: [
                          Expanded(
                            child: TextField(
                              controller: durasiCtrl,
                              keyboardType: TextInputType.number,
                              decoration: InputDecoration(
                                labelText: curTipe == ItemType.rental
                                    ? 'Lama Sewa'
                                    : 'Durasi Penggunaan Jasa',
                                border: const OutlineInputBorder(),
                              ),
                            ),
                          ),
                          const SizedBox(width: 10),
                          DropdownButton<String>(
                            value: curUnitDurasi,
                            items: _durationUnitOptions
                                .map((u) => DropdownMenuItem<String>(
                                      value: u,
                                      child: Text(u[0].toUpperCase() + u.substring(1)),
                                    ))
                                .toList(),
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
                  final newHarga = isCatalogItem
                      ? item.customHarga
                      : (double.tryParse(hargaCtrl.text) ?? item.customHarga);
                  final newQty = int.tryParse(qtyCtrl.text) ?? item.kuantitas;
                  final newDurasi = (int.tryParse(durasiCtrl.text) ?? item.durasiSewa).clamp(1, 3650);
                  final newDiskon = double.tryParse(diskonItemCtrl.text) ?? 0.0;

                  pos.updateCartItem(
                    item.id,
                    nama: newNama.isNotEmpty ? newNama : item.customNama,
                    harga: newHarga,
                    kuantitas: newQty,
                    tipe: isCatalogItem ? item.tipe : curTipe,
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
    ).whenComplete(() {
      namaCtrl.dispose();
      hargaCtrl.dispose();
      qtyCtrl.dispose();
      durasiCtrl.dispose();
      catatanCtrl.dispose();
      diskonItemCtrl.dispose();
    });
  }

  // 3. DIALOG ATUR NAMA PELANGGAN & CATATAN NOTA ORDER
  void _showAturPelangganModal(BuildContext context) {
    final pos = Provider.of<PosProvider>(context, listen: false);
    final custCtrl = TextEditingController(text: pos.namaPelanggan);
    final noteCtrl = TextEditingController(text: pos.catatanTransaksi);

    showDialog(
      context: context,
      builder: (ctx) => AlertDialog(
        insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        title: const Row(
          children: [
            Icon(Icons.person_pin_rounded, color: AppTheme.primaryBlue),
            SizedBox(width: 8),
            Expanded(child: Text('Informasi Pelanggan & Meja', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16))),
          ],
        ),
        content: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 380),
          child: SingleChildScrollView(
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

            return SafeArea(
              top: false,
              child: SizedBox(
                height: MediaQuery.sizeOf(context).height * 0.85,
                child: Column(
                  children: [
                    Container(
                      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
                      decoration: const BoxDecoration(
                        border: Border(bottom: BorderSide(color: AppTheme.cardBorder)),
                      ),
                      child: Row(
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: [
                          Expanded(
                            child: Row(
                              children: [
                                const Icon(Icons.assignment_turned_in_rounded, color: AppTheme.primaryBlue),
                                const SizedBox(width: 10),
                                Expanded(
                                  child: Column(
                                    crossAxisAlignment: CrossAxisAlignment.start,
                                    children: [
                                      const Text('Pelacak Sewa & Status Jasa', maxLines: 1, overflow: TextOverflow.ellipsis, style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
                                      Text('Unit: ${posProv.activeUnitNama} • ${orders.length} pesanan', maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                                    ],
                                  ),
                                ),
                              ],
                            ),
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
                              ? const Center(
                                  child: Padding(
                                    padding: EdgeInsets.all(24),
                                    child: Column(
                                      mainAxisSize: MainAxisSize.min,
                                      children: [
                                        Icon(Icons.check_circle_outline_rounded, size: 48, color: AppTheme.accentGreen),
                                        SizedBox(height: 12),
                                        Text('Semua Layanan & Sewa Selesai', textAlign: TextAlign.center, style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
                                        SizedBox(height: 4),
                                        Text('Tidak ada barang yang sedang dipinjam atau jasa yang bertugas saat ini.', textAlign: TextAlign.center, style: TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                                      ],
                                    ),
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
                                          Wrap(
                                            alignment: WrapAlignment.spaceBetween,
                                            crossAxisAlignment: WrapCrossAlignment.center,
                                            spacing: 8,
                                            runSpacing: 6,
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
                                              Text(
                                                'Order #${o['id']} (Trx #${o['trx_id']})',
                                                style: const TextStyle(fontSize: 12, color: AppTheme.textMuted),
                                              ),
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
                                          Align(
                                            alignment: Alignment.centerRight,
                                            child: Wrap(
                                              spacing: 8,
                                              runSpacing: 8,
                                              alignment: WrapAlignment.end,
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
                                                  OutlinedButton(
                                                    onPressed: () => posProv.updateServiceOrderStatus(orderId, 'in_progress'),
                                                    child: const Text('Mulai Kerjakan'),
                                                  ),
                                                  ElevatedButton(
                                                    style: ElevatedButton.styleFrom(backgroundColor: AppTheme.primaryBlue, foregroundColor: Colors.white),
                                                    onPressed: () => posProv.updateServiceOrderStatus(orderId, 'ready'),
                                                    child: const Text('Siap Diambil'),
                                                  ),
                                                  ElevatedButton(
                                                    style: ElevatedButton.styleFrom(backgroundColor: AppTheme.accentGreen, foregroundColor: Colors.white),
                                                    onPressed: () => posProv.updateServiceOrderStatus(orderId, 'completed'),
                                                    child: const Text('Serahkan / Selesai'),
                                                  ),
                                                ],
                                              ],
                                            ),
                                          ),
                                        ],
                                      ),
                                    );
                                  },
                                ),
                    ),
                  ],
                ),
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
        insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        title: const Row(
          children: [
            Icon(Icons.assignment_return_rounded, color: AppTheme.accentGreen),
            SizedBox(width: 8),
            Expanded(child: Text('Pengembalian Barang Sewa', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16))),
          ],
        ),
        content: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 380),
          child: SingleChildScrollView(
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
