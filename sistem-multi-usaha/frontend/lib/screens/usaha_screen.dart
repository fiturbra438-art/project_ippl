import 'package:flutter/material.dart';
import 'package:intl/intl.dart';
import 'package:provider/provider.dart';
import '../models/usaha.dart';
import '../models/user_model.dart';
import '../providers/auth_provider.dart';
import '../providers/usaha_provider.dart';
import '../providers/pos_provider.dart';
import '../theme/app_theme.dart';
import '../widgets/responsive_layout.dart';
import '../widgets/app_sidebar.dart';
import '../widgets/app_drawer.dart';
import '../widgets/app_navigator.dart';
import '../widgets/qris_config_dialog.dart';
import 'dashboard_screen.dart';
import 'pos_screen.dart';

class UsahaScreen extends StatelessWidget {
  const UsahaScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final isMobile = ResponsiveLayout.isMobile(context);

    return Scaffold(
      appBar: isMobile
          ? AppBar(
              backgroundColor: AppTheme.surfaceWhite,
              elevation: 0,
              title: const Text(
                'Unit Usaha',
                style: TextStyle(color: AppTheme.primaryBlue, fontWeight: FontWeight.bold),
              ),
              actions: [
                IconButton(
                  icon: const Icon(Icons.add_circle_outline_rounded, color: AppTheme.primaryBlue),
                  onPressed: () => _showTambahUsahaDialog(context),
                ),
              ],
            )
          : null,
      drawer: isMobile ? const AppMobileDrawer(activeRoute: 'usaha') : null,
      body: Row(
        children: [
          if (!isMobile) const AppSidebar(activeRoute: 'usaha'),
          Expanded(
            child: SafeArea(
              child: Padding(
                padding: EdgeInsets.symmetric(
                  horizontal: isMobile ? 16 : 32,
                  vertical: 24,
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    if (!isMobile) _buildDesktopHeader(context),
                    if (!isMobile) const SizedBox(height: 20),
                    _buildFilterAndSearchBar(context),
                    const SizedBox(height: 20),
                    Expanded(
                      child: _buildUsahaList(context, isMobile),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
      floatingActionButton: isMobile
          ? FloatingActionButton(
              backgroundColor: AppTheme.primaryBlue,
              foregroundColor: Colors.white,
              onPressed: () => _showTambahUsahaDialog(context),
              child: const Icon(Icons.add),
            )
          : null,
      bottomNavigationBar: isMobile ? _buildMobileBottomBar(context) : null,
    );
  }

  Widget _buildDesktopHeader(BuildContext context) {
    return Row(
      mainAxisAlignment: MainAxisAlignment.spaceBetween,
      children: [
        const Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                'Kelola Unit Usaha',
                style: TextStyle(
                  fontSize: 24,
                  fontWeight: FontWeight.w800,
                  color: AppTheme.textPrimary,
                ),
              ),
              SizedBox(height: 4),
              Text(
                'Daftar entitas usaha, monitoring profitabilitas, dan klasifikasi BCG.',
                style: TextStyle(fontSize: 14, color: AppTheme.textSecondary),
              ),
            ],
          ),
        ),
        const SizedBox(width: 12),
        ElevatedButton.icon(
          onPressed: () => _showTambahUsahaDialog(context),
          icon: const Icon(Icons.add_rounded, size: 20),
          label: const Text('Tambah Unit Usaha'),
        ),
      ],
    );
  }

  Widget _buildFilterAndSearchBar(BuildContext context) {
    final provider = context.watch<UsahaProvider>();
    final categories = ['Semua', 'Star', 'Cash Cow', 'Question Mark', 'Dog'];
    final isCompact = ResponsiveLayout.isCompactPhone(context);

    final searchField = TextField(
      onChanged: provider.setSearchQuery,
      decoration: InputDecoration(
        hintText: 'Cari usaha, jenis, atau lokasi...',
        prefixIcon: const Icon(Icons.search_rounded, color: AppTheme.textSecondary),
        filled: true,
        fillColor: AppTheme.surfaceWhite,
        contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
        enabledBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(12),
          borderSide: const BorderSide(color: AppTheme.cardBorder),
        ),
        focusedBorder: OutlineInputBorder(
          borderRadius: BorderRadius.circular(12),
          borderSide: const BorderSide(color: AppTheme.primaryBlue, width: 1.5),
        ),
      ),
    );

    final filterDropdown = Container(
      padding: const EdgeInsets.symmetric(horizontal: 12),
      decoration: BoxDecoration(
        color: AppTheme.surfaceWhite,
        borderRadius: BorderRadius.circular(12),
        border: Border.all(color: AppTheme.cardBorder),
      ),
      child: DropdownButtonHideUnderline(
        child: DropdownButton<String>(
          isExpanded: true,
          value: provider.filterKategori,
          icon: const Icon(Icons.filter_list_rounded, color: AppTheme.primaryBlue),
          items: categories.map((cat) {
            return DropdownMenuItem(
              value: cat,
              child: Text(cat, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 14)),
            );
          }).toList(),
          onChanged: (val) {
            if (val != null) provider.setFilterKategori(val);
          },
        ),
      ),
    );

    if (isCompact) {
      return Column(
        children: [
          searchField,
          const SizedBox(height: 10),
          SizedBox(width: double.infinity, child: filterDropdown),
        ],
      );
    }

    return Row(
      children: [
        Expanded(child: searchField),
        const SizedBox(width: 12),
        SizedBox(width: 190, child: filterDropdown),
      ],
    );
  }

  Widget _buildUsahaList(BuildContext context, bool isMobile) {
    final provider = context.watch<UsahaProvider>();
    final auth = context.watch<AuthProvider>();
    final currency = NumberFormat.currency(locale: 'id_ID', symbol: 'Rp ', decimalDigits: 0);

    final currentUser = auth.currentUser;
    final bool isOwnerOrAuditor = currentUser?.role == UserRole.owner || currentUser?.role == UserRole.auditor;
    final List<int> unitAksesIds = currentUser?.unitAksesIds ?? [];

    // Filter unit usaha berdasarkan penempatan wewenang oleh Owner
    final displayList = provider.getDaftarUsahaForUser(unitAksesIds, isOwnerOrAuditor);

    if (displayList.isEmpty) {
      return Center(
        child: Container(
          padding: const EdgeInsets.all(32),
          decoration: BoxDecoration(
            color: AppTheme.surfaceWhite,
            borderRadius: BorderRadius.circular(16),
            border: Border.all(color: AppTheme.cardBorder),
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              const Icon(Icons.storefront_outlined, size: 56, color: AppTheme.primaryBlue),
              const SizedBox(height: 16),
              Text(
                isOwnerOrAuditor
                    ? 'Belum Ada Unit Usaha Terdaftar'
                    : 'Akses Unit Usaha Belum Diberikan',
                style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold, color: AppTheme.textPrimary),
              ),
              const SizedBox(height: 6),
              Text(
                isOwnerOrAuditor
                    ? 'Klik tombol "Tambah Unit Usaha" di atas untuk mendaftarkan cabang baru, kafe, retail, atau gudang Anda.'
                    : 'Hubungi Owner bisnis untuk menambahkan penempatan akun Anda ke cabang unit usaha yang dikelola.',
                textAlign: TextAlign.center,
                style: const TextStyle(fontSize: 13, color: AppTheme.textSecondary),
              ),
              if (isOwnerOrAuditor) ...[
                const SizedBox(height: 18),
                ElevatedButton.icon(
                  onPressed: () => _showTambahUsahaDialog(context),
                  icon: const Icon(Icons.add_rounded, size: 18),
                  label: const Text('Tambah Unit Usaha Sekarang'),
                ),
              ],
            ],
          ),
        ),
      );
    }

    if (isMobile) {
      return ListView.separated(
        padding: const EdgeInsets.only(bottom: 80),
        itemCount: displayList.length,
        separatorBuilder: (_, __) => const SizedBox(height: 12),
        itemBuilder: (context, index) => _buildCardMobile(context, displayList[index], currency),
      );
    }

    return GridView.builder(
      gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
        maxCrossAxisExtent: 560,
        mainAxisExtent: 268,
        crossAxisSpacing: 16,
        mainAxisSpacing: 16,
      ),
      itemCount: displayList.length,
      itemBuilder: (context, index) => _buildCardDesktop(context, displayList[index], currency),
    );
  }

  Widget _buildCardDesktop(BuildContext context, UsahaModel usaha, NumberFormat currency) {
    return Container(
      padding: const EdgeInsets.all(20),
      decoration: BoxDecoration(
        color: AppTheme.surfaceWhite,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: AppTheme.cardBorder),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              CircleAvatar(
                radius: 20,
                backgroundColor: AppTheme.lightBlueBg,
                child: const Icon(Icons.storefront_rounded, color: AppTheme.primaryBlue, size: 20),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      usaha.nama,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: AppTheme.textPrimary),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      '${usaha.jenisUsaha} • ${usaha.lokasi}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary),
                    ),
                  ],
                ),
              ),
              Column(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  _buildTag(usaha.kategoriPortofolio),
                  const SizedBox(height: 4),
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                    decoration: BoxDecoration(
                      color: usaha.hasPos ? AppTheme.lightGreenBg : const Color(0xFFF1F5F9),
                      borderRadius: BorderRadius.circular(4),
                    ),
                    child: Text(
                      usaha.hasPos ? 'POS Aktif' : 'Non-POS (Gudang)',
                      style: TextStyle(
                        fontSize: 10,
                        fontWeight: FontWeight.bold,
                        color: usaha.hasPos ? AppTheme.accentGreen : AppTheme.textSecondary,
                      ),
                    ),
                  ),
                ],
              ),
            ],
          ),
          const Divider(color: AppTheme.cardBorder),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Flexible(child: _buildMiniMetric('Pendapatan', currency.format(usaha.pendapatanBulanIni), AppTheme.textPrimary)),
              const SizedBox(width: 8),
              Flexible(child: _buildMiniMetric('Laba Bersih', currency.format(usaha.labaBersih), AppTheme.accentGreen)),
              const SizedBox(width: 8),
              Flexible(child: _buildMiniMetric('Growth', '+${usaha.pertumbuhanPersen}%', AppTheme.primaryBlue)),
            ],
          ),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              if (usaha.hasPos)
                Flexible(
                  child: OutlinedButton.icon(
                    onPressed: () {
                      context.read<PosProvider>().setActiveUnit(usaha.id, usaha.nama);
                      AppNavigator.pushFullscreen(context, const PosScreen());
                    },
                    icon: const Icon(Icons.point_of_sale_rounded, size: 15),
                    label: const Text('Kasir POS', overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12)),
                    style: OutlinedButton.styleFrom(
                      foregroundColor: AppTheme.primaryBlue,
                      side: const BorderSide(color: AppTheme.secondaryBlue),
                      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
                    ),
                  ),
                )
              else
                Flexible(
                  child: Container(
                    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                    decoration: BoxDecoration(color: const Color(0xFFF1F5F9), borderRadius: BorderRadius.circular(8)),
                    child: const Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Icon(Icons.inventory_2_outlined, size: 14, color: AppTheme.textSecondary),
                        SizedBox(width: 6),
                        Flexible(
                          child: Text('Unit Tanpa Kasir', overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 11, color: AppTheme.textSecondary, fontWeight: FontWeight.bold)),
                        ),
                      ],
                    ),
                  ),
                ),
              const SizedBox(width: 6),
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (usaha.hasPos && context.read<AuthProvider>().currentUser?.role == UserRole.owner)
                    IconButton(
                      visualDensity: VisualDensity.compact,
                      constraints: const BoxConstraints(minWidth: 34, minHeight: 34),
                      padding: EdgeInsets.zero,
                      tooltip: 'Atur QRIS GoBiz',
                      icon: const Icon(Icons.qr_code_2_rounded, size: 19, color: AppTheme.accentGreen),
                      onPressed: () {
                        showDialog(
                          context: context,
                          builder: (_) => QrisConfigDialog(
                            unitId: usaha.id,
                            unitName: usaha.nama,
                          ),
                        );
                      },
                    ),
                  IconButton(
                    visualDensity: VisualDensity.compact,
                    constraints: const BoxConstraints(minWidth: 34, minHeight: 34),
                    padding: EdgeInsets.zero,
                    tooltip: usaha.hasPos ? 'Matikan Fitur Kasir' : 'Aktifkan Fitur Kasir',
                    icon: Icon(
                      usaha.hasPos ? Icons.point_of_sale_rounded : Icons.money_off_csred_rounded,
                      size: 19,
                      color: usaha.hasPos ? AppTheme.primaryBlue : AppTheme.textMuted,
                    ),
                    onPressed: () async {
                      final provider = context.read<UsahaProvider>();
                      final success = await provider.toggleHasPos(usaha.id);
                      if (!context.mounted) return;
                      ScaffoldMessenger.of(context).showSnackBar(
                        SnackBar(
                          content: Text(
                            success
                                ? 'Status kasir untuk ${usaha.nama} berhasil diubah.'
                                : (provider.lastError ?? 'Gagal mengubah status kasir.'),
                          ),
                        ),
                      );
                    },
                  ),
                  IconButton(
                    visualDensity: VisualDensity.compact,
                    constraints: const BoxConstraints(minWidth: 34, minHeight: 34),
                    padding: EdgeInsets.zero,
                    tooltip: 'Hapus Unit Usaha',
                    icon: const Icon(Icons.delete_outline_rounded, size: 19, color: Color(0xFFDC2626)),
                    onPressed: () => _konfirmasiHapusUsaha(context, usaha),
                  ),
                  TextButton(
                    style: TextButton.styleFrom(
                      padding: const EdgeInsets.symmetric(horizontal: 8),
                      minimumSize: const Size(44, 34),
                    ),
                    onPressed: () => _showDetailUsahaDialog(context, usaha),
                    child: const Text('Detail', style: TextStyle(color: AppTheme.primaryBlue, fontSize: 13)),
                  ),
                ],
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildCardMobile(BuildContext context, UsahaModel usaha, NumberFormat currency) {
    return Container(
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: AppTheme.surfaceWhite,
        borderRadius: BorderRadius.circular(14),
        border: Border.all(color: AppTheme.cardBorder),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Expanded(
                child: Text(
                  usaha.nama,
                  style: const TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: AppTheme.textPrimary),
                ),
              ),
              _buildTag(usaha.kategoriPortofolio),
            ],
          ),
          const SizedBox(height: 4),
          Text('${usaha.jenisUsaha} • ${usaha.lokasi}', style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
          const SizedBox(height: 12),
          Wrap(
            alignment: WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 8,
            runSpacing: 6,
            children: [
              if (usaha.hasPos)
                OutlinedButton.icon(
                  onPressed: () {
                    context.read<PosProvider>().setActiveUnit(usaha.id, usaha.nama);
                    AppNavigator.pushFullscreen(context, const PosScreen());
                  },
                  icon: const Icon(Icons.point_of_sale_rounded, size: 16),
                  label: const Text('Kasir POS', style: TextStyle(fontSize: 12)),
                  style: OutlinedButton.styleFrom(
                    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
                  ),
                )
              else
                const Text('Tanpa Kasir', style: TextStyle(fontSize: 12, color: AppTheme.textMuted)),
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (usaha.hasPos && context.read<AuthProvider>().currentUser?.role == UserRole.owner)
                    IconButton(
                      visualDensity: VisualDensity.compact,
                      constraints: const BoxConstraints(minWidth: 36, minHeight: 36),
                      padding: EdgeInsets.zero,
                      tooltip: 'Atur QRIS GoBiz',
                      icon: const Icon(Icons.qr_code_2_rounded, color: AppTheme.accentGreen),
                      onPressed: () {
                        showDialog(
                          context: context,
                          builder: (_) => QrisConfigDialog(
                            unitId: usaha.id,
                            unitName: usaha.nama,
                          ),
                        );
                      },
                    ),
                  IconButton(
                    visualDensity: VisualDensity.compact,
                    constraints: const BoxConstraints(minWidth: 36, minHeight: 36),
                    padding: EdgeInsets.zero,
                    tooltip: 'Lihat Detail Unit',
                    icon: const Icon(Icons.info_outline_rounded, color: AppTheme.primaryBlue),
                    onPressed: () => _showDetailUsahaDialog(context, usaha),
                  ),
                  IconButton(
                    visualDensity: VisualDensity.compact,
                    constraints: const BoxConstraints(minWidth: 36, minHeight: 36),
                    padding: EdgeInsets.zero,
                    tooltip: usaha.hasPos ? 'Matikan Kasir' : 'Aktifkan Kasir',
                    icon: Icon(
                      usaha.hasPos ? Icons.point_of_sale_rounded : Icons.money_off_csred_rounded,
                      color: usaha.hasPos ? AppTheme.primaryBlue : AppTheme.textMuted,
                    ),
                    onPressed: () async {
                      final provider = context.read<UsahaProvider>();
                      final success = await provider.toggleHasPos(usaha.id);
                      if (!context.mounted) return;
                      ScaffoldMessenger.of(context).showSnackBar(
                        SnackBar(
                          content: Text(
                            success
                                ? 'Status kasir untuk ${usaha.nama} berhasil diubah.'
                                : (provider.lastError ?? 'Gagal mengubah status kasir.'),
                          ),
                        ),
                      );
                    },
                  ),
                  IconButton(
                    visualDensity: VisualDensity.compact,
                    constraints: const BoxConstraints(minWidth: 36, minHeight: 36),
                    padding: EdgeInsets.zero,
                    tooltip: 'Hapus Unit Usaha',
                    icon: const Icon(Icons.delete_outline_rounded, color: Color(0xFFDC2626)),
                    onPressed: () => _konfirmasiHapusUsaha(context, usaha),
                  ),
                ],
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildMiniMetric(String label, String value, Color valueColor) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(label, style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary)),
        const SizedBox(height: 2),
        Text(value, style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold, color: valueColor)),
      ],
    );
  }

  Widget _buildTag(String kategori) {
    Color bg = AppTheme.lightBlueBg;
    Color text = AppTheme.primaryBlue;

    if (kategori == 'Star') {
      bg = const Color(0xFFFEF3C7);
      text = const Color(0xFFD97706);
    } else if (kategori == 'Cash Cow') {
      bg = AppTheme.lightGreenBg;
      text = AppTheme.accentGreen;
    } else if (kategori == 'Question Mark') {
      bg = const Color(0xFFF3E8FF);
      text = const Color(0xFF7E22CE);
    }

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(6),
      ),
      child: Text(
        kategori,
        style: TextStyle(color: text, fontSize: 11, fontWeight: FontWeight.bold),
      ),
    );
  }

  void _showDetailUsahaDialog(BuildContext context, UsahaModel usaha) {
    final currency = NumberFormat.currency(locale: 'id_ID', symbol: 'Rp ', decimalDigits: 0);

    showDialog(
      context: context,
      builder: (ctx) => Dialog(
        insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 550),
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
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            usaha.nama,
                            style: const TextStyle(fontSize: 20, fontWeight: FontWeight.bold, color: AppTheme.textPrimary),
                          ),
                          const SizedBox(height: 4),
                          Text(
                            '${usaha.jenisUsaha} • ${usaha.lokasi}',
                            style: const TextStyle(fontSize: 13, color: AppTheme.textSecondary),
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(width: 8),
                    _buildTag(usaha.kategoriPortofolio),
                  ],
                ),
                const Divider(height: 28),
                const Text('Kinerja Keuangan Bulan Ini', style: TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: AppTheme.textPrimary)),
                const SizedBox(height: 12),
                LayoutBuilder(
                  builder: (context, constraints) {
                    final cards = [
                      Container(
                        padding: const EdgeInsets.all(12),
                        decoration: BoxDecoration(color: AppTheme.lightBlueBg, borderRadius: BorderRadius.circular(10)),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            const Text('Pendapatan', style: TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                            const SizedBox(height: 4),
                            FittedBox(
                              fit: BoxFit.scaleDown,
                              alignment: Alignment.centerLeft,
                              child: Text(currency.format(usaha.pendapatanBulanIni), style: const TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
                            ),
                          ],
                        ),
                      ),
                      Container(
                        padding: const EdgeInsets.all(12),
                        decoration: BoxDecoration(color: const Color(0xFFFEF2F2), borderRadius: BorderRadius.circular(10)),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            const Text('Pengeluaran', style: TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                            const SizedBox(height: 4),
                            FittedBox(
                              fit: BoxFit.scaleDown,
                              alignment: Alignment.centerLeft,
                              child: Text(currency.format(usaha.pengeluaranBulanIni), style: const TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: Color(0xFFDC2626))),
                            ),
                          ],
                        ),
                      ),
                      Container(
                        padding: const EdgeInsets.all(12),
                        decoration: BoxDecoration(color: AppTheme.lightGreenBg, borderRadius: BorderRadius.circular(10)),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            const Text('Laba Bersih', style: TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                            const SizedBox(height: 4),
                            FittedBox(
                              fit: BoxFit.scaleDown,
                              alignment: Alignment.centerLeft,
                              child: Text(currency.format(usaha.labaBersih), style: const TextStyle(fontSize: 14, fontWeight: FontWeight.bold, color: AppTheme.accentGreen)),
                            ),
                          ],
                        ),
                      ),
                    ];
                    if (constraints.maxWidth < 360) {
                      return Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          cards[0],
                          const SizedBox(height: 8),
                          cards[1],
                          const SizedBox(height: 8),
                          cards[2],
                        ],
                      );
                    }
                    return Row(
                      children: [
                        Expanded(child: cards[0]),
                        const SizedBox(width: 10),
                        Expanded(child: cards[1]),
                        const SizedBox(width: 10),
                        Expanded(child: cards[2]),
                      ],
                    );
                  },
                ),
                const SizedBox(height: 18),
                Container(
                  padding: const EdgeInsets.all(14),
                  decoration: BoxDecoration(
                    color: const Color(0xFFF8FAFC),
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: AppTheme.cardBorder),
                  ),
                  child: Column(
                    children: [
                      Row(
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: [
                          const Flexible(child: Text('Pertumbuhan Penjualan', style: TextStyle(fontSize: 13, color: AppTheme.textSecondary))),
                          const SizedBox(width: 8),
                          Text('+${usaha.pertumbuhanPersen}% YoY', style: const TextStyle(fontSize: 13, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
                        ],
                      ),
                      const Divider(height: 16),
                      Row(
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: [
                          const Text('Sistem Kasir POS', style: TextStyle(fontSize: 13, color: AppTheme.textSecondary)),
                          const SizedBox(width: 8),
                          Flexible(
                            child: Text(
                              usaha.hasPos ? 'Aktif (Mesin Kasir)' : 'Non-Aktif (Gudang)',
                              textAlign: TextAlign.right,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                fontSize: 13,
                                fontWeight: FontWeight.bold,
                                color: usaha.hasPos ? AppTheme.accentGreen : AppTheme.textMuted,
                              ),
                            ),
                          ),
                        ],
                      ),
                      const Divider(height: 16),
                      Row(
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: [
                          const Text('Status Operasional', style: TextStyle(fontSize: 13, color: AppTheme.textSecondary)),
                          const SizedBox(width: 8),
                          Flexible(
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                Container(width: 8, height: 8, decoration: const BoxDecoration(color: AppTheme.accentGreen, shape: BoxShape.circle)),
                                const SizedBox(width: 6),
                                const Flexible(
                                  child: Text('Beroperasi Normal', overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold, color: AppTheme.accentGreen)),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
                const SizedBox(height: 20),
                Align(
                  alignment: Alignment.centerRight,
                  child: Wrap(
                    spacing: 10,
                    runSpacing: 8,
                    alignment: WrapAlignment.end,
                    children: [
                      TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Tutup')),
                      if (usaha.hasPos)
                        ElevatedButton.icon(
                          onPressed: () {
                            Navigator.pop(ctx);
                            context.read<PosProvider>().setActiveUnit(usaha.id, usaha.nama);
                            AppNavigator.pushFullscreen(context, const PosScreen());
                          },
                          icon: const Icon(Icons.point_of_sale_rounded, size: 16),
                          label: const Text('Buka Kasir POS'),
                        ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  void _konfirmasiHapusUsaha(BuildContext context, UsahaModel usaha) {
    final messenger = ScaffoldMessenger.of(context);
    showDialog(
      context: context,
      builder: (ctx) => AlertDialog(
        insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        title: const Row(
          children: [
            Icon(Icons.warning_amber_rounded, color: Color(0xFFDC2626)),
            SizedBox(width: 8),
            Expanded(
              child: Text('Konfirmasi Hapus Usaha', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 16)),
            ),
          ],
        ),
        content: Text('Apakah Anda yakin ingin menonaktifkan dan menghapus "${usaha.nama}" dari sistem? Data transaksi historis tetap diarsipkan di Audit Log.'),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Batal')),
          ElevatedButton(
            style: ElevatedButton.styleFrom(backgroundColor: const Color(0xFFDC2626), foregroundColor: Colors.white),
            onPressed: () async {
              final provider = context.read<UsahaProvider>();
              final success = await provider.hapusUsaha(usaha.id);
              if (!ctx.mounted) return;
              if (success) Navigator.pop(ctx);
              messenger.showSnackBar(
                SnackBar(
                  content: Text(
                    success
                        ? 'Unit usaha "${usaha.nama}" berhasil dihapus.'
                        : (provider.lastError ?? 'Gagal menghapus unit usaha.'),
                  ),
                ),
              );
            },
            child: const Text('Ya, Hapus Usaha'),
          ),
        ],
      ),
    );
  }

  void _showTambahUsahaDialog(BuildContext context) {
    final messenger = ScaffoldMessenger.of(context);
    final namaCtrl = TextEditingController();
    final jenisCtrl = TextEditingController();
    final lokasiCtrl = TextEditingController();
    String selectedKategori = 'Star';
    bool usePos = true;

    showDialog(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (dialogCtx, setDialogState) => AlertDialog(
          insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
          title: const Text('Tambah Unit Usaha Baru', style: TextStyle(fontWeight: FontWeight.bold)),
          content: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: SizedBox(
              width: double.maxFinite,
              child: SingleChildScrollView(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    TextField(
                      controller: namaCtrl,
                      decoration: const InputDecoration(labelText: 'Nama Usaha', border: OutlineInputBorder()),
                    ),
                    const SizedBox(height: 12),
                    TextField(
                      controller: jenisCtrl,
                      decoration: const InputDecoration(labelText: 'Jenis Usaha (misal: F&B, Jasa, Gudang)', border: OutlineInputBorder()),
                    ),
                    const SizedBox(height: 12),
                    TextField(
                      controller: lokasiCtrl,
                      decoration: const InputDecoration(labelText: 'Lokasi / Alamat', border: OutlineInputBorder()),
                    ),
                    const SizedBox(height: 14),
                    Material(
                      color: AppTheme.lightBlueBg,
                      shape: RoundedRectangleBorder(
                        borderRadius: BorderRadius.circular(10),
                        side: BorderSide(color: AppTheme.secondaryBlue.withAlpha(40)),
                      ),
                      clipBehavior: Clip.antiAlias,
                      child: SwitchListTile(
                        dense: true,
                        value: usePos,
                        activeThumbColor: AppTheme.accentGreen,
                        onChanged: (val) => setDialogState(() => usePos = val),
                        title: const Text('Gunakan Mesin Kasir (POS)', style: TextStyle(fontWeight: FontWeight.bold, fontSize: 13)),
                        subtitle: Text(
                          usePos ? 'Cocok untuk Kafe, Toko Retail, dll' : 'Cocok untuk Gudang, Pabrik, Distribusi',
                          style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          actions: [
            TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Batal')),
            ElevatedButton(
              onPressed: () async {
                if (namaCtrl.text.trim().isEmpty) return;
                final provider = context.read<UsahaProvider>();
                final success = await provider.tambahUsaha(
                  UsahaModel(
                    id: 0,
                    nama: namaCtrl.text.trim(),
                    jenisUsaha: jenisCtrl.text.trim(),
                    lokasi: lokasiCtrl.text.trim(),
                    kategoriPortofolio: selectedKategori,
                    pendapatanBulanIni: 0,
                    pengeluaranBulanIni: 0,
                    pertumbuhanPersen: 0,
                    hasPos: usePos,
                  ),
                );
                if (!ctx.mounted) return;
                if (success) Navigator.pop(ctx);
                messenger.showSnackBar(
                  SnackBar(
                    content: Text(
                      success
                          ? 'Unit usaha berhasil ditambahkan.'
                          : (provider.lastError ?? 'Gagal menambahkan unit usaha.'),
                    ),
                  ),
                );
              },
              child: const Text('Simpan'),
            ),
          ],
        ),
      ),
    ).whenComplete(() {
      namaCtrl.dispose();
      jenisCtrl.dispose();
      lokasiCtrl.dispose();
    });
  }

  Widget _buildMobileBottomBar(BuildContext context) {
    return BottomNavigationBar(
      currentIndex: 1,
      onTap: (index) {
        if (index == 0) {
          Navigator.pushReplacement(context, MaterialPageRoute(builder: (_) => const DashboardScreen()));
        }
      },
      selectedItemColor: AppTheme.primaryBlue,
      unselectedItemColor: AppTheme.textSecondary,
      type: BottomNavigationBarType.fixed,
      backgroundColor: AppTheme.surfaceWhite,
      items: const [
        BottomNavigationBarItem(icon: Icon(Icons.dashboard_rounded), label: 'Beranda'),
        BottomNavigationBarItem(icon: Icon(Icons.storefront_rounded), label: 'Usaha'),
      ],
    );
  }
}
