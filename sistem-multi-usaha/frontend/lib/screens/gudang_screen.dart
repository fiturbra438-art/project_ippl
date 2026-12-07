import 'package:flutter/material.dart';
import 'package:intl/intl.dart';
import 'package:provider/provider.dart';
import '../models/gudang_model.dart';
import '../models/user_model.dart';
import '../providers/auth_provider.dart';
import '../providers/gudang_provider.dart';
import '../providers/permintaan_stok_provider.dart';
import '../providers/produk_provider.dart';
import '../providers/usaha_provider.dart';
import '../services/csv_import_service.dart';
import '../theme/app_theme.dart';
import '../widgets/app_drawer.dart';
import '../widgets/responsive_layout.dart';
import '../widgets/app_navigator.dart';
import 'dashboard_screen.dart';
import 'manager_dashboard_screen.dart';
import 'permintaan_stok_screen.dart';

class GudangScreen extends StatefulWidget {
  const GudangScreen({super.key});

  @override
  State<GudangScreen> createState() => _GudangScreenState();
}

class _GudangScreenState extends State<GudangScreen> with SingleTickerProviderStateMixin {
  late TabController _tabController;

  @override
  void initState() {
    super.initState();
    _tabController = TabController(length: 3, vsync: this);
    _tabController.addListener(_handleTabChanged);
    WidgetsBinding.instance.addPostFrameCallback((_) => _initGudangData());
  }

  void _handleTabChanged() {
    if (mounted) {
      setState(() {});
    }
  }

  Future<void> _initGudangData() async {
    if (!mounted) return;
    final auth = context.read<AuthProvider>();
    final usahaProv = context.read<UsahaProvider>();
    await usahaProv.fetchUsahaFromApi();
    if (!mounted) return;

    final user = auth.currentUser;
    final isOwnerOrAuditor =
        user?.role == UserRole.owner || user?.role == UserRole.auditor;
    final unitAkses = user?.unitAksesIds ?? const <int>[];
    final accessible = usahaProv.getDaftarUsahaForUser(unitAkses, isOwnerOrAuditor);

    int? activeUnitId = auth.selectedUnitId;
    if (activeUnitId == null ||
        (accessible.isNotEmpty && !accessible.any((u) => u.id == activeUnitId))) {
      if (accessible.isNotEmpty) {
        activeUnitId = accessible.first.id;
      } else if (unitAkses.isNotEmpty) {
        activeUnitId = unitAkses.first;
      }
      if (activeUnitId != null && auth.selectedUnitId != activeUnitId) {
        auth.setSelectedUnit(activeUnitId);
      }
    }

    await _loadUnitData(activeUnitId);
  }

  Future<void> _loadUnitData(int? unitId) async {
    if (!mounted) return;
    final produkProv = context.read<ProdukProvider>();
    final gudangProv = context.read<GudangProvider>();
    final permintaanProv = Provider.of<PermintaanStokProvider?>(context, listen: false);
    await Future.wait([
      produkProv.fetchProdukFromApi(unitId: unitId),
      gudangProv.fetchTransferUnitsFromApi(),
      gudangProv.fetchTransferFromApi(unitId: unitId),
      gudangProv.fetchOpnameFromApi(unitId: unitId),
      gudangProv.fetchMutasiFromApi(unitId: unitId),
      if (permintaanProv != null) permintaanProv.fetchPermintaanFromApi(),
    ]);
  }

  @override
  void dispose() {
    _tabController.removeListener(_handleTabChanged);
    _tabController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final isMobile = ResponsiveLayout.isMobile(context);
    final auth = context.watch<AuthProvider>();
    final usahaProv = context.watch<UsahaProvider>();
    final user = auth.currentUser;
    final isAdminGudang = user?.role == UserRole.adminGudang;
    final isOwnerOrAuditor =
        user?.role == UserRole.owner || user?.role == UserRole.auditor;
    final accessibleUnits = usahaProv.getDaftarUsahaForUser(
      user?.unitAksesIds ?? const <int>[],
      isOwnerOrAuditor,
    );
    final dropdownValue =
        accessibleUnits.any((u) => u.id == auth.selectedUnitId)
            ? auth.selectedUnitId
            : null;

    return Scaffold(
      appBar: AppBar(
        backgroundColor: AppTheme.surfaceWhite,
        elevation: 0,
        leading: isAdminGudang
            ? null
            : IconButton(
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
                isAdminGudang ? 'Portal Gudang & Logistik' : 'Gudang, Transfer & Stok Opname',
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(color: AppTheme.textPrimary, fontWeight: FontWeight.bold, fontSize: 18),
              ),
            ),
            if (accessibleUnits.isNotEmpty) ...[
              const SizedBox(width: 8),
              Flexible(
                child: ConstrainedBox(
                  constraints: BoxConstraints(maxWidth: isMobile ? 140 : 210),
                  child: Container(
                    padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                    decoration: BoxDecoration(
                      color: AppTheme.lightBlueBg,
                      borderRadius: BorderRadius.circular(8),
                      border: Border.all(color: AppTheme.secondaryBlue.withAlpha(50)),
                    ),
                    child: DropdownButtonHideUnderline(
                      child: DropdownButton<int>(
                        isExpanded: true,
                        value: dropdownValue,
                        hint: const Text('Unit', overflow: TextOverflow.ellipsis, style: TextStyle(fontSize: 12, color: AppTheme.primaryBlue)),
                        isDense: true,
                        items: accessibleUnits
                            .map((u) => DropdownMenuItem<int>(
                                  value: u.id,
                                  child: Text(
                                    u.nama,
                                    overflow: TextOverflow.ellipsis,
                                    style: const TextStyle(
                                      fontSize: 12,
                                      fontWeight: FontWeight.bold,
                                      color: AppTheme.primaryBlue,
                                    ),
                                  ),
                                ))
                            .toList(),
                        onChanged: (val) {
                          if (val != null) {
                            auth.setSelectedUnit(val);
                            _loadUnitData(val);
                          }
                        },
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ],
        ),
        actions: [
          Builder(
            builder: (ctx) {
              final pendingRestock = Provider.of<PermintaanStokProvider?>(ctx)?.pendingCount ?? 0;
              if (isMobile) {
                return IconButton(
                  tooltip: 'Permintaan Stok',
                  onPressed: () => AppNavigator.pushFullscreen(context, const PermintaanStokScreen()),
                  icon: Badge(
                    isLabelVisible: pendingRestock > 0,
                    label: Text('$pendingRestock'),
                    child: const Icon(Icons.add_shopping_cart_rounded, size: 20, color: AppTheme.primaryBlue),
                  ),
                );
              }
              return TextButton.icon(
                onPressed: () => AppNavigator.pushFullscreen(context, const PermintaanStokScreen()),
                icon: Badge(
                  isLabelVisible: pendingRestock > 0,
                  label: Text('$pendingRestock'),
                  child: const Icon(Icons.add_shopping_cart_rounded, size: 18, color: AppTheme.primaryBlue),
                ),
                label: const Text(
                  'Permintaan Stok',
                  style: TextStyle(color: AppTheme.primaryBlue, fontWeight: FontWeight.bold),
                ),
              );
            },
          ),
          if (isMobile)
            IconButton(
              tooltip: 'Impor CSV',
              onPressed: () => _showImportDialog(context),
              icon: const Icon(Icons.upload_file_rounded, size: 20, color: AppTheme.primaryBlue),
            )
          else
            TextButton.icon(
              onPressed: () => _showImportDialog(context),
              icon: const Icon(Icons.upload_file_rounded, size: 18, color: AppTheme.primaryBlue),
              label: const Text('Impor CSV', style: TextStyle(color: AppTheme.primaryBlue, fontWeight: FontWeight.bold)),
            ),
          if (isAdminGudang)
            IconButton(
              tooltip: 'Keluar / Logout Gudang',
              icon: const Icon(Icons.logout_rounded, color: Color(0xFFEF4444)),
              onPressed: () => AppMobileDrawer.confirmLogout(context),
            ),
          SizedBox(width: isMobile ? 4 : 8),
        ],
        bottom: TabBar(
          controller: _tabController,
          isScrollable: isMobile,
          tabAlignment: isMobile ? TabAlignment.start : TabAlignment.fill,
          labelColor: AppTheme.primaryBlue,
          unselectedLabelColor: AppTheme.textSecondary,
          indicatorColor: AppTheme.primaryBlue,
          tabs: const [
            Tab(icon: Icon(Icons.compare_arrows_rounded, size: 18), text: 'Transfer Antar-Unit'),
            Tab(icon: Icon(Icons.fact_check_rounded, size: 18), text: 'Stok Opname'),
            Tab(icon: Icon(Icons.swap_vert_rounded, size: 18), text: 'Mutasi Masuk/Keluar'),
          ],
        ),
      ),
      body: SafeArea(
        top: false,
        child: TabBarView(
          controller: _tabController,
          children: [
            _buildTransferTab(context, isMobile),
            _buildOpnameTab(context, isMobile),
            _buildMutasiTab(context, isMobile),
          ],
        ),
      ),
      floatingActionButton: _tabController.index == 2
          ? null
          : FloatingActionButton.extended(
              backgroundColor: AppTheme.primaryBlue,
              foregroundColor: Colors.white,
              onPressed: () {
                if (_tabController.index == 0) {
                  _showKirimTransferDialog(context);
                } else if (_tabController.index == 1) {
                  _showCatatOpnameDialog(context);
                }
              },
              icon: const Icon(Icons.add),
              label: Text(
                _tabController.index == 0 ? 'Kirim / Minta Stok' : 'Input Stok Opname',
              ),
            ),
    );
  }

  Widget _buildTransferTab(BuildContext context, bool isMobile) {
    final gudang = context.watch<GudangProvider>();
    final auth = context.watch<AuthProvider>();
    final user = auth.currentUser;
    final isOwner = user?.role == UserRole.owner;
    final userUnitIds = user?.unitAksesIds ?? const <int>[];
    final selectedUnitId = auth.selectedUnitId;
    final dateFormat = DateFormat('dd MMM yyyy, HH:mm');

    if (gudang.daftarTransfer.isEmpty) {
      return const Center(
        child: Padding(
          padding: EdgeInsets.all(24),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(Icons.compare_arrows_rounded, size: 48, color: AppTheme.textMuted),
              SizedBox(height: 12),
              Text(
                'Belum ada transfer stok antar-unit.',
                style: TextStyle(fontWeight: FontWeight.bold, fontSize: 15, color: AppTheme.textPrimary),
              ),
              SizedBox(height: 6),
              Text(
                'Gunakan tombol "+ Kirim / Minta Stok" untuk mengirim stok ke unit lain atau meminta stok dari unit lain.',
                textAlign: TextAlign.center,
                style: TextStyle(fontSize: 12, color: AppTheme.textSecondary),
              ),
            ],
          ),
        ),
      );
    }

    return ListView.separated(
      padding: EdgeInsets.fromLTRB(isMobile ? 16 : 32, 20, isMobile ? 16 : 32, 88),
      itemCount: gudang.daftarTransfer.length,
      separatorBuilder: (_, __) => const SizedBox(height: 12),
      itemBuilder: (context, index) {
        final t = gudang.daftarTransfer[index];
        final isPending = t.status == StatusTransfer.pending;
        final isOutgoing = selectedUnitId != null && t.unitAsalId == selectedUnitId;
        final isIncoming = selectedUnitId != null && t.unitTujuanId == selectedUnitId;
        final canActAsSource = isOwner || userUnitIds.contains(t.unitAsalId);
        final canActAsTarget = isOwner || userUnitIds.contains(t.unitTujuanId);

        final auditParts = <String>[
          if (t.pemohon != null && t.pemohon!.isNotEmpty) 'Pemohon: ${t.pemohon}',
          if (t.disetujuiOleh != null && t.disetujuiOleh!.isNotEmpty) 'Disetujui: ${t.disetujuiOleh}',
          if (t.dikirimOleh != null && t.dikirimOleh!.isNotEmpty) 'Dikirim: ${t.dikirimOleh}',
          if (t.diterimaOleh != null && t.diterimaOleh!.isNotEmpty) 'Diterima: ${t.diterimaOleh}',
          if (t.dibatalkanOleh != null && t.dibatalkanOleh!.isNotEmpty) 'Dibatalkan: ${t.dibatalkanOleh}',
        ];

        return Container(
          padding: const EdgeInsets.all(18),
          decoration: BoxDecoration(
            color: AppTheme.surfaceWhite,
            borderRadius: BorderRadius.circular(16),
            border: Border.all(
              color: isPending ? const Color(0xFFF59E0B).withAlpha(110) : AppTheme.cardBorder,
            ),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  Expanded(
                    child: Row(
                      children: [
                        const Icon(Icons.local_shipping_outlined, color: AppTheme.primaryBlue, size: 22),
                        const SizedBox(width: 10),
                        Expanded(
                          child: Text(
                            t.namaProduk,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 15),
                          ),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(width: 8),
                  Wrap(
                    spacing: 6,
                    runSpacing: 4,
                    children: [
                      if (isOutgoing || isIncoming)
                        Container(
                          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                          decoration: BoxDecoration(
                            color: isIncoming ? AppTheme.lightGreenBg : AppTheme.lightBlueBg,
                            borderRadius: BorderRadius.circular(8),
                          ),
                          child: Text(
                            isIncoming ? 'MASUK' : 'KELUAR',
                            style: TextStyle(
                              fontSize: 10,
                              fontWeight: FontWeight.bold,
                              color: isIncoming ? AppTheme.accentGreen : AppTheme.primaryBlue,
                            ),
                          ),
                        ),
                      Container(
                        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
                        decoration: BoxDecoration(
                          color: isPending
                              ? const Color(0xFFFEF3C7)
                              : (t.status == StatusTransfer.diterima || t.status == StatusTransfer.disetujui || t.status == StatusTransfer.dikirim
                                  ? AppTheme.lightGreenBg
                                  : const Color(0xFFFEF2F2)),
                          borderRadius: BorderRadius.circular(8),
                        ),
                        child: Text(
                          t.status.name.toUpperCase(),
                          style: TextStyle(
                            fontSize: 11,
                            fontWeight: FontWeight.bold,
                            color: isPending
                                ? const Color(0xFFD97706)
                                : (t.status == StatusTransfer.diterima || t.status == StatusTransfer.disetujui || t.status == StatusTransfer.dikirim
                                    ? AppTheme.accentGreen
                                    : const Color(0xFFDC2626)),
                          ),
                        ),
                      ),
                    ],
                  ),
                ],
              ),
              const SizedBox(height: 12),
              Row(
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        const Text('Dari Unit Asal:', style: TextStyle(fontSize: 11, color: AppTheme.textMuted)),
                        Text(t.namaUnitAsal, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 13)),
                      ],
                    ),
                  ),
                  const Padding(
                    padding: EdgeInsets.symmetric(horizontal: 6),
                    child: Icon(Icons.arrow_forward_rounded, size: 18, color: AppTheme.textMuted),
                  ),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.end,
                      children: [
                        const Text('Ke Unit Tujuan:', style: TextStyle(fontSize: 11, color: AppTheme.textMuted)),
                        Text(t.namaUnitTujuan, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontWeight: FontWeight.w600, fontSize: 13)),
                      ],
                    ),
                  ),
                ],
              ),
              if (auditParts.isNotEmpty) ...[
                const SizedBox(height: 8),
                Text(
                  auditParts.join(' • '),
                  style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                ),
              ],
              if (t.alasanPenolakan != null && t.alasanPenolakan!.isNotEmpty) ...[
                const SizedBox(height: 6),
                Text(
                  'Alasan ditolak: "${t.alasanPenolakan}"',
                  style: const TextStyle(fontSize: 12, fontStyle: FontStyle.italic, color: Color(0xFFDC2626)),
                ),
              ],
              const SizedBox(height: 12),
              Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 12,
                runSpacing: 10,
                children: [
                  Text('Jumlah: ${t.jumlah} unit • Diajukan: ${dateFormat.format(t.waktuKirim)}', style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                  if (isPending && canActAsSource)
                    Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      children: [
                        OutlinedButton(
                          onPressed: () => _showRejectionDialog(context, t.id),
                          style: OutlinedButton.styleFrom(foregroundColor: const Color(0xFFDC2626)),
                          child: const Text('Tolak'),
                        ),
                        TextButton(
                          onPressed: () => _runTransferAction(
                            context,
                            () => gudang.batalkanTransfer(t.id),
                            'Permintaan transfer dibatalkan.',
                          ),
                          child: const Text('Batalkan'),
                        ),
                        ElevatedButton(
                          onPressed: () => _runTransferAction(
                            context,
                            () => gudang.setujuiTransfer(t.id),
                            'Transfer disetujui & stok unit asal direservasi.',
                          ),
                          style: ElevatedButton.styleFrom(
                            backgroundColor: AppTheme.accentGreen,
                            foregroundColor: Colors.white,
                          ),
                          child: const Text('Setujui'),
                        ),
                      ],
                    )
                  else if (isPending)
                    Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        Container(
                          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
                          decoration: BoxDecoration(
                            color: const Color(0xFFFEF3C7),
                            borderRadius: BorderRadius.circular(8),
                          ),
                          child: Text(
                            'Menunggu persetujuan ${t.namaUnitAsal}',
                            style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: Color(0xFF92400E)),
                          ),
                        ),
                        TextButton(
                          onPressed: () => _runTransferAction(
                            context,
                            () => gudang.batalkanTransfer(t.id),
                            'Permintaan transfer dibatalkan.',
                          ),
                          child: const Text('Batalkan'),
                        ),
                      ],
                    ),
                  if (t.status == StatusTransfer.disetujui && canActAsSource)
                    Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      children: [
                        TextButton(
                          onPressed: () => _runTransferAction(
                            context,
                            () => gudang.batalkanTransfer(t.id),
                            'Transfer dibatalkan dan reservasi dilepas.',
                          ),
                          child: const Text('Batalkan'),
                        ),
                        ElevatedButton(
                          onPressed: () => _runTransferAction(
                            context,
                            () => gudang.kirimTransfer(t.id),
                            'Stok asal telah dikurangi dan barang dikirim.',
                          ),
                          child: const Text('Kirim Barang'),
                        ),
                      ],
                    )
                  else if (t.status == StatusTransfer.disetujui)
                    Wrap(
                      spacing: 8,
                      runSpacing: 8,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        Container(
                          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
                          decoration: BoxDecoration(
                            color: AppTheme.lightBlueBg,
                            borderRadius: BorderRadius.circular(8),
                          ),
                          child: Text(
                            'Disetujui — Menunggu pengiriman dari ${t.namaUnitAsal}',
                            style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: AppTheme.primaryBlue),
                          ),
                        ),
                        TextButton(
                          onPressed: () => _runTransferAction(
                            context,
                            () => gudang.batalkanTransfer(t.id),
                            'Transfer dibatalkan dan reservasi dilepas.',
                          ),
                          child: const Text('Batalkan'),
                        ),
                      ],
                    ),
                  if (t.status == StatusTransfer.dikirim && canActAsTarget)
                    ElevatedButton(
                      onPressed: () => _runTransferAction(
                        context,
                        () => gudang.konfirmasiPenerimaan(t.id),
                        'Penerimaan barang dicatat & stok unit tujuan bertambah.',
                      ),
                      style: ElevatedButton.styleFrom(
                        backgroundColor: AppTheme.accentGreen,
                        foregroundColor: Colors.white,
                      ),
                      child: const Text('Konfirmasi Diterima'),
                    )
                  else if (t.status == StatusTransfer.dikirim)
                    Container(
                      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
                      decoration: BoxDecoration(
                        color: AppTheme.lightBlueBg,
                        borderRadius: BorderRadius.circular(8),
                      ),
                      child: Text(
                        'Dalam pengiriman — Menunggu konfirmasi ${t.namaUnitTujuan}',
                        style: const TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: AppTheme.primaryBlue),
                      ),
                    ),
                ],
              ),
            ],
          ),
        );
      },
    );
  }

  Future<void> _runTransferAction(
    BuildContext context,
    Future<bool> Function() action,
    String successMessage,
  ) async {
    final produkProv = context.read<ProdukProvider>();
    final activeUnitId = context.read<AuthProvider>().selectedUnitId;
    final success = await action();
    if (!context.mounted) return;
    if (success) {
      await produkProv.fetchProdukFromApi(unitId: activeUnitId);
      if (!context.mounted) return;
    }
    final error = context.read<GudangProvider>().lastError;
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        backgroundColor: success ? AppTheme.accentGreen : const Color(0xFFDC2626),
        content: Text(success ? successMessage : (error ?? 'Aksi transfer gagal.')),
      ),
    );
  }

  Future<void> _showRejectionDialog(BuildContext context, int id) async {
    final reasonController = TextEditingController();
    final reason = await showDialog<String>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('Tolak transfer stok'),
        content: TextField(
          controller: reasonController,
          autofocus: true,
          decoration: const InputDecoration(labelText: 'Alasan penolakan'),
          maxLines: 3,
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialogContext),
            child: const Text('Batal'),
          ),
          ElevatedButton(
            onPressed: () {
              final value = reasonController.text.trim();
              if (value.isNotEmpty) Navigator.pop(dialogContext, value);
            },
            child: const Text('Tolak'),
          ),
        ],
      ),
    );
    reasonController.dispose();
    if (reason == null || !context.mounted) return;
    await _runTransferAction(
      context,
      () => context.read<GudangProvider>().tolakTransfer(id, alasan: reason),
      'Permintaan transfer ditolak.',
    );
  }

  Widget _buildOpnameTab(BuildContext context, bool isMobile) {
    final gudang = context.watch<GudangProvider>();
    final dateFormat = DateFormat('dd MMM yyyy');

    if (gudang.daftarOpname.isEmpty) {
      return const Center(
        child: Padding(
          padding: EdgeInsets.all(24),
          child: Text('Belum ada catatan stok opname untuk unit ini.', style: TextStyle(color: AppTheme.textSecondary)),
        ),
      );
    }

    return ListView.separated(
      padding: EdgeInsets.symmetric(horizontal: isMobile ? 16 : 32, vertical: 20),
      itemCount: gudang.daftarOpname.length,
      separatorBuilder: (_, __) => const SizedBox(height: 12),
      itemBuilder: (context, index) {
        final o = gudang.daftarOpname[index];
        final isMatch = o.selisih == 0;

        return Container(
          padding: const EdgeInsets.all(18),
          decoration: BoxDecoration(
            color: AppTheme.surfaceWhite,
            borderRadius: BorderRadius.circular(16),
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
                      o.namaProduk,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 15),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Text(dateFormat.format(o.tanggal), style: const TextStyle(fontSize: 12, color: AppTheme.textMuted)),
                ],
              ),
              const SizedBox(height: 4),
              Text(o.namaUnit, style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
              const Divider(height: 18),
              Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 12,
                runSpacing: 6,
                children: [
                  Text('Sistem: ${o.stokSistem} unit', style: const TextStyle(fontSize: 13)),
                  Text('Fisik: ${o.stokFisik} unit', style: const TextStyle(fontSize: 13, fontWeight: FontWeight.bold)),
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 3),
                    decoration: BoxDecoration(
                      color: isMatch ? AppTheme.lightGreenBg : const Color(0xFFFEF2F2),
                      borderRadius: BorderRadius.circular(6),
                    ),
                    child: Text(
                      isMatch ? 'Selisih: Cocok' : 'Selisih: ${o.selisih} unit',
                      style: TextStyle(
                        fontSize: 12,
                        fontWeight: FontWeight.bold,
                        color: isMatch ? AppTheme.accentGreen : const Color(0xFFDC2626),
                      ),
                    ),
                  ),
                ],
              ),
              if (o.alasan.isNotEmpty) ...[
                const SizedBox(height: 8),
                Text('Catatan penyesuaian: "${o.alasan}"', style: const TextStyle(fontSize: 12, fontStyle: FontStyle.italic, color: AppTheme.textMuted)),
              ],
            ],
          ),
        );
      },
    );
  }

  Widget _buildMutasiTab(BuildContext context, bool isMobile) {
    final gudang = context.watch<GudangProvider>();
    final dateFormat = DateFormat('dd MMM yyyy, HH:mm');

    if (gudang.daftarMutasi.isEmpty) {
      return const Center(
        child: Padding(
          padding: EdgeInsets.all(24),
          child: Text(
            'Belum ada riwayat mutasi stok masuk/keluar pada unit ini.',
            textAlign: TextAlign.center,
            style: TextStyle(color: AppTheme.textSecondary),
          ),
        ),
      );
    }

    return ListView.separated(
      padding: EdgeInsets.symmetric(horizontal: isMobile ? 16 : 32, vertical: 20),
      itemCount: gudang.daftarMutasi.length,
      separatorBuilder: (_, __) => const SizedBox(height: 10),
      itemBuilder: (context, index) {
        final m = gudang.daftarMutasi[index];
        final isMasuk = m.jenis == 'MASUK';

        return Container(
          padding: const EdgeInsets.all(16),
          decoration: BoxDecoration(
            color: AppTheme.surfaceWhite,
            borderRadius: BorderRadius.circular(14),
            border: Border.all(color: AppTheme.cardBorder),
          ),
          child: Row(
            children: [
              Container(
                padding: const EdgeInsets.all(10),
                decoration: BoxDecoration(
                  color: isMasuk ? AppTheme.lightGreenBg : const Color(0xFFFEF2F2),
                  borderRadius: BorderRadius.circular(10),
                ),
                child: Icon(
                  isMasuk ? Icons.call_received_rounded : Icons.call_made_rounded,
                  color: isMasuk ? AppTheme.accentGreen : const Color(0xFFDC2626),
                  size: 20,
                ),
              ),
              const SizedBox(width: 14),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(m.namaProduk, style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 14)),
                    const SizedBox(height: 2),
                    Text('Sumber/Tujuan: ${m.sumberTujuan}', style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                  ],
                ),
              ),
              Column(
                crossAxisAlignment: CrossAxisAlignment.end,
                children: [
                  Text(
                    '${isMasuk ? '+' : '-'}${m.jumlah} unit',
                    style: TextStyle(
                      fontWeight: FontWeight.bold,
                      fontSize: 14,
                      color: isMasuk ? AppTheme.accentGreen : const Color(0xFFDC2626),
                    ),
                  ),
                  const SizedBox(height: 2),
                  Text(dateFormat.format(m.tanggal), style: const TextStyle(fontSize: 11, color: AppTheme.textMuted)),
                ],
              ),
            ],
          ),
        );
      },
    );
  }

  Future<void> _showImportDialog(BuildContext context) async {
    final unitId = context.read<AuthProvider>().selectedUnitId;
    final produkProvider = context.read<ProdukProvider>();
    var rows = <CsvImportRow>[];
    var errors = <CsvParseError>[];
    String? fileName;
    String? submitError;
    var busy = false;

    await showDialog<void>(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, setLocalState) => AlertDialog(
          insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
          title: const Text('Impor Produk & Stok (CSV)', style: TextStyle(fontWeight: FontWeight.bold)),
          content: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 460),
            child: SizedBox(
              width: double.maxFinite,
              child: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  const Text(
                    'Format kolom: SKU, Nama, Harga Beli, Harga Jual, Stok, Min Stok (opsional). Semua baris harus valid; impor bersifat all-or-nothing.',
                    style: TextStyle(fontSize: 12, color: AppTheme.textMuted),
                  ),
                  const SizedBox(height: 12),
                  OutlinedButton.icon(
                    onPressed: busy
                        ? null
                        : () async {
                            setLocalState(() {
                              busy = true;
                              submitError = null;
                            });
                            final text = await pickCsvFile();
                            if (!ctx.mounted) return;
                            if (text == null) {
                              setLocalState(() => busy = false);
                              return;
                            }
                            final parsed = parseProdukCsv(text);
                            setLocalState(() {
                              rows = parsed.rows;
                              errors = parsed.errors;
                              fileName = 'File CSV dipilih';
                              busy = false;
                            });
                          },
                    icon: const Icon(Icons.file_upload_outlined),
                    label: Text(busy ? 'Membaca file...' : 'Pilih file CSV'),
                  ),
                  if (fileName != null) ...[
                    const SizedBox(height: 8),
                    Text(fileName!, style: const TextStyle(fontSize: 12, fontWeight: FontWeight.w600)),
                  ],
                  if (rows.isNotEmpty) ...[
                    const SizedBox(height: 8),
                    Text('${rows.length} baris siap diimpor:', style: const TextStyle(fontWeight: FontWeight.w600)),
                    const SizedBox(height: 4),
                    ...rows.take(5).map((row) => Text('• ${row.sku} — ${row.nama} (${row.stok})', style: const TextStyle(fontSize: 12))),
                    if (rows.length > 5) const Text('...', style: TextStyle(fontSize: 12)),
                  ],
                  if (errors.isNotEmpty) ...[
                    const SizedBox(height: 8),
                    const Text('Kesalahan validasi:', style: TextStyle(color: Color(0xFFDC2626), fontWeight: FontWeight.w600)),
                    ...errors.take(8).map((error) => Text('Baris ${error.baris}: ${error.pesan}', style: const TextStyle(fontSize: 12, color: Color(0xFFDC2626)))),
                    if (errors.length > 8) Text('... dan ${errors.length - 8} kesalahan lain', style: const TextStyle(fontSize: 12, color: Color(0xFFDC2626))),
                  ],
                  if (submitError != null) ...[
                    const SizedBox(height: 8),
                    Text(submitError!, style: const TextStyle(fontSize: 12, color: Color(0xFFDC2626))),
                  ],
                  if (unitId == null) ...[
                    const SizedBox(height: 8),
                    const Text('Pilih unit usaha terlebih dahulu sebelum mengimpor.', style: TextStyle(fontSize: 12, color: Color(0xFFDC2626))),
                  ],
                ],
              ),
            ),
            ),
          ),
          actions: [
            TextButton(onPressed: busy ? null : () => Navigator.pop(ctx), child: const Text('Batal')),
            ElevatedButton(
              onPressed: (busy || unitId == null || rows.isEmpty || errors.isNotEmpty)
                  ? null
                  : () async {
                      setLocalState(() {
                        busy = true;
                        submitError = null;
                      });
                      final error = await produkProvider.importProdukBatch(
                        unitId,
                        rows.map((row) => row.toJson()).toList(),
                      );
                      if (!ctx.mounted) return;
                      setLocalState(() {
                        busy = false;
                        submitError = error;
                      });
                      if (error == null) {
                        Navigator.pop(ctx);
                        ScaffoldMessenger.of(context).showSnackBar(
                          SnackBar(content: Text('${rows.length} produk berhasil diimpor.')),
                        );
                      }
                    },
              child: Text(busy ? 'Mengimpor...' : 'Impor'),
            ),
          ],
        ),
      ),
    );
  }

  Future<void> _showKirimTransferDialog(BuildContext context) async {
    final messenger = ScaffoldMessenger.of(context);
    final gudangProv = context.read<GudangProvider>();
    final produkProv = context.read<ProdukProvider>();
    final usahaProv = context.read<UsahaProvider>();
    final activeUnitId = context.read<AuthProvider>().selectedUnitId;
    if (activeUnitId == null) {
      messenger.showSnackBar(
        const SnackBar(content: Text('Pilih unit usaha terlebih dahulu sebelum membuat transfer stok.')),
      );
      return;
    }

    if (gudangProv.daftarUnitMitra.isEmpty) {
      await gudangProv.fetchTransferUnitsFromApi();
    }
    if (!context.mounted) return;

    final allUnits = gudangProv.daftarUnitMitra.isNotEmpty
        ? gudangProv.daftarUnitMitra
        : usahaProv.rawDaftarUsaha
            .map((u) => TransferUnitOption(id: u.id, nama: u.nama, jenisUsaha: u.jenisUsaha, lokasi: u.lokasi))
            .toList();

    final partnerUnits = allUnits.where((u) => u.id != activeUnitId).toList();
    if (partnerUnits.isEmpty) {
      messenger.showSnackBar(
        const SnackBar(content: Text('Diperlukan minimal 2 unit usaha aktif untuk transfer stok antar-tempat.')),
      );
      return;
    }

    final activeUnit = allUnits.firstWhere(
      (u) => u.id == activeUnitId,
      orElse: () => TransferUnitOption(id: activeUnitId, nama: 'Unit Aktif'),
    );

    List<UnitTransferProduct> fallbackLocalProducts(int sourceUnitId) {
      return produkProv.daftarProduk
          .where((p) => p.unitId == sourceUnitId && !p.isJasa)
          .map(
            (p) => UnitTransferProduct(
              id: p.id,
              unitId: p.unitId,
              nama: p.nama,
              sku: p.sku,
              stok: p.stok,
              reservedQty: 0,
              stokTersedia: p.stok,
              satuan: p.satuan,
            ),
          )
          .toList();
    }

    Future<List<UnitTransferProduct>> loadSourceProducts(int sourceUnitId) async {
      final fetched = await gudangProv.fetchUnitProductsForTransfer(sourceUnitId);
      if (fetched.isNotEmpty) return fetched;
      return fallbackLocalProducts(sourceUnitId);
    }

    bool isRequestMode = false; // false = Kirim Keluar (asal=aktif), true = Minta Masuk (tujuan=aktif)
    int selectedPartnerId = partnerUnits.first.id;
    var sourceProducts = await loadSourceProducts(activeUnitId);
    if (!context.mounted) return;

    int? selectedProdukId = sourceProducts.isNotEmpty ? sourceProducts.first.id : null;
    bool loadingProducts = false;
    bool submitting = false;
    String? inlineError;
    final qtyCtrl = TextEditingController();

    await showDialog<void>(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (dialogCtx, setDialogState) {
          final partnerUnit = partnerUnits.firstWhere(
            (u) => u.id == selectedPartnerId,
            orElse: () => partnerUnits.first,
          );
          final sourceUnit = isRequestMode ? partnerUnit : activeUnit;
          final targetUnit = isRequestMode ? activeUnit : partnerUnit;
          final selectedProduct = selectedProdukId == null
              ? null
              : sourceProducts.cast<UnitTransferProduct?>().firstWhere(
                    (p) => p?.id == selectedProdukId,
                    orElse: () => null,
                  );

          Future<void> reloadForSource(int nextSourceId) async {
            setDialogState(() {
              loadingProducts = true;
              inlineError = null;
            });
            final list = await loadSourceProducts(nextSourceId);
            if (!dialogCtx.mounted) return;
            setDialogState(() {
              sourceProducts = list;
              selectedProdukId = list.isNotEmpty ? list.first.id : null;
              loadingProducts = false;
            });
          }

          return AlertDialog(
            insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
            title: Text(
              isRequestMode ? 'Minta Stok dari Unit Lain' : 'Kirim Transfer Stok ke Unit Lain',
              style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 17),
            ),
            content: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 440),
              child: SizedBox(
                width: double.maxFinite,
                child: SingleChildScrollView(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Wrap(
                        spacing: 8,
                        runSpacing: 8,
                        children: [
                          ChoiceChip(
                            label: const Text('Kirim Stok (Keluar)'),
                            selected: !isRequestMode,
                            onSelected: submitting
                                ? null
                                : (selected) {
                                    if (!selected || !isRequestMode) return;
                                    setDialogState(() {
                                      isRequestMode = false;
                                      inlineError = null;
                                    });
                                    reloadForSource(activeUnitId);
                                  },
                          ),
                          ChoiceChip(
                            label: const Text('Minta Stok (Masuk)'),
                            selected: isRequestMode,
                            onSelected: submitting
                                ? null
                                : (selected) {
                                    if (!selected || isRequestMode) return;
                                    setDialogState(() {
                                      isRequestMode = true;
                                      inlineError = null;
                                    });
                                    reloadForSource(selectedPartnerId);
                                  },
                          ),
                        ],
                      ),
                      const SizedBox(height: 12),
                      Container(
                        width: double.infinity,
                        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
                        decoration: BoxDecoration(
                          color: AppTheme.lightBlueBg,
                          borderRadius: BorderRadius.circular(10),
                        ),
                        child: Row(
                          children: [
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  const Text('Unit Asal (Pengirim)', style: TextStyle(fontSize: 10, color: AppTheme.textSecondary)),
                                  Text(sourceUnit.nama, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
                                ],
                              ),
                            ),
                            const Padding(
                              padding: EdgeInsets.symmetric(horizontal: 8),
                              child: Icon(Icons.arrow_forward_rounded, size: 18, color: AppTheme.primaryBlue),
                            ),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.end,
                                children: [
                                  const Text('Unit Tujuan (Penerima)', style: TextStyle(fontSize: 10, color: AppTheme.textSecondary)),
                                  Text(targetUnit.nama, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 12, fontWeight: FontWeight.bold, color: AppTheme.primaryBlue)),
                                ],
                              ),
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(height: 12),
                      DropdownButtonFormField<int>(
                        key: ValueKey('partner_${isRequestMode}_$selectedPartnerId'),
                        isExpanded: true,
                        initialValue: selectedPartnerId,
                        decoration: InputDecoration(
                          labelText: isRequestMode ? 'Pilih Unit Asal (Sumber Stok)' : 'Pilih Unit Tujuan (Penerima)',
                          border: const OutlineInputBorder(),
                        ),
                        items: partnerUnits
                            .map((u) => DropdownMenuItem<int>(value: u.id, child: Text(u.nama, overflow: TextOverflow.ellipsis)))
                            .toList(),
                        onChanged: submitting
                            ? null
                            : (val) {
                                if (val == null || val == selectedPartnerId) return;
                                setDialogState(() {
                                  selectedPartnerId = val;
                                  inlineError = null;
                                });
                                if (isRequestMode) {
                                  reloadForSource(val);
                                }
                              },
                      ),
                      const SizedBox(height: 12),
                      if (loadingProducts)
                        const Padding(
                          padding: EdgeInsets.symmetric(vertical: 16),
                          child: Center(child: CircularProgressIndicator(strokeWidth: 2)),
                        )
                      else if (sourceProducts.isEmpty)
                        Container(
                          width: double.infinity,
                          padding: const EdgeInsets.all(12),
                          decoration: BoxDecoration(
                            color: const Color(0xFFFEF3C7),
                            borderRadius: BorderRadius.circular(8),
                          ),
                          child: Text(
                            'Belum ada produk barang/rental yang tersedia di ${sourceUnit.nama}.',
                            style: const TextStyle(fontSize: 12, color: Color(0xFF92400E)),
                          ),
                        )
                      else ...[
                        DropdownButtonFormField<int>(
                          key: ValueKey('prod_tr_${sourceUnit.id}_$selectedProdukId'),
                          isExpanded: true,
                          initialValue: selectedProdukId,
                          decoration: InputDecoration(
                            labelText: 'Pilih Produk di ${sourceUnit.nama}',
                            border: const OutlineInputBorder(),
                          ),
                          items: sourceProducts
                              .map(
                                (p) => DropdownMenuItem<int>(
                                  value: p.id,
                                  child: Text(
                                    '${p.nama} • Tersedia: ${p.stokTersedia} ${p.satuan}',
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                ),
                              )
                              .toList(),
                          onChanged: submitting
                              ? null
                              : (val) => setDialogState(() {
                                    selectedProdukId = val;
                                    inlineError = null;
                                  }),
                        ),
                        if (selectedProduct != null && selectedProduct.reservedQty > 0) ...[
                          const SizedBox(height: 6),
                          Text(
                            'Stok fisik: ${selectedProduct.stok} • Direservasi transfer lain: ${selectedProduct.reservedQty} • Bebas: ${selectedProduct.stokTersedia}',
                            style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary),
                          ),
                        ],
                        const SizedBox(height: 12),
                        TextField(
                          controller: qtyCtrl,
                          keyboardType: TextInputType.number,
                          decoration: InputDecoration(
                            labelText: isRequestMode ? 'Jumlah Stok yang Diminta' : 'Jumlah Unit Dikirim',
                            hintText: selectedProduct != null ? 'Maks. ${selectedProduct.stokTersedia}' : null,
                            border: const OutlineInputBorder(),
                          ),
                        ),
                      ],
                      if (inlineError != null) ...[
                        const SizedBox(height: 8),
                        Text(inlineError!, style: const TextStyle(fontSize: 12, color: Color(0xFFDC2626))),
                      ],
                    ],
                  ),
                ),
              ),
            ),
            actions: [
              TextButton(onPressed: submitting ? null : () => Navigator.pop(ctx), child: const Text('Batal')),
              ElevatedButton(
                onPressed: (submitting || loadingProducts || selectedProduct == null)
                    ? null
                    : () async {
                        final qty = int.tryParse(qtyCtrl.text.trim()) ?? 0;
                        if (qty <= 0) {
                          setDialogState(() => inlineError = 'Jumlah transfer harus lebih dari 0.');
                          return;
                        }
                        if (qty > selectedProduct.stokTersedia) {
                          setDialogState(
                            () => inlineError =
                                'Stok tersedia di ${sourceUnit.nama} hanya ${selectedProduct.stokTersedia} ${selectedProduct.satuan}.',
                          );
                          return;
                        }
                        setDialogState(() {
                          submitting = true;
                          inlineError = null;
                        });
                        final ok = await gudangProv.kirimTransferStok(
                          TransferStokModel(
                            id: 0,
                            unitAsalId: sourceUnit.id,
                            namaUnitAsal: sourceUnit.nama,
                            unitTujuanId: targetUnit.id,
                            namaUnitTujuan: targetUnit.nama,
                            produkId: selectedProduct.id,
                            namaProduk: selectedProduct.nama,
                            jumlah: qty,
                            waktuKirim: DateTime.now(),
                          ),
                          activeUnitId: activeUnitId,
                        );
                        if (!dialogCtx.mounted) return;
                        setDialogState(() => submitting = false);
                        if (ok) {
                          Navigator.pop(ctx);
                          messenger.showSnackBar(
                            SnackBar(
                              backgroundColor: AppTheme.accentGreen,
                              content: Text(
                                isRequestMode
                                    ? 'Permintaan transfer dari ${sourceUnit.nama} berhasil diajukan.'
                                    : 'Permintaan pengiriman ke ${targetUnit.nama} berhasil diajukan.',
                              ),
                            ),
                          );
                        } else {
                          setDialogState(
                            () => inlineError = gudangProv.lastError ?? 'Pengajuan transfer stok gagal.',
                          );
                        }
                      },
                child: Text(submitting ? 'Mengirim...' : (isRequestMode ? 'Ajukan Permintaan' : 'Ajukan Pengiriman')),
              ),
            ],
          );
        },
      ),
    ).whenComplete(qtyCtrl.dispose);
  }

  void _showCatatOpnameDialog(BuildContext context) {
    final messenger = ScaffoldMessenger.of(context);
    final gudangProv = context.read<GudangProvider>();
    final produkProv = context.read<ProdukProvider>();
    final unitId = context.read<AuthProvider>().selectedUnitId;
    if (unitId == null) {
      messenger.showSnackBar(
        const SnackBar(content: Text('Pilih unit usaha terlebih dahulu sebelum mencatat stok opname.')),
      );
      return;
    }
    final products = produkProv.daftarProduk.where((p) => p.unitId == unitId && !p.isJasa).toList();
    if (products.isEmpty) {
      messenger.showSnackBar(
        const SnackBar(content: Text('Belum ada produk barang/rental pada unit ini untuk dicatat stok opname.')),
      );
      return;
    }
    final fisikCtrl = TextEditingController();
    final alasanCtrl = TextEditingController();
    int selectedProduct = products.first.id;

    showDialog(
      context: context,
      builder: (ctx) => StatefulBuilder(builder: (dialogCtx, setDialogState) => AlertDialog(
        insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
        title: const Text('Catat Stok Opname Fisik', style: TextStyle(fontWeight: FontWeight.bold)),
        content: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 420),
          child: SizedBox(
            width: double.maxFinite,
            child: SingleChildScrollView(
              child: Column(mainAxisSize: MainAxisSize.min, children: [
                DropdownButtonFormField<int>(
                  isExpanded: true,
                  initialValue: selectedProduct,
                  decoration: const InputDecoration(labelText: 'Pilih Produk', border: OutlineInputBorder()),
                  items: products.map((p) => DropdownMenuItem(value: p.id, child: Text('${p.nama} • Sistem: ${p.stok}', overflow: TextOverflow.ellipsis))).toList(),
                  onChanged: (value) => setDialogState(() => selectedProduct = value!),
                ),
                const SizedBox(height: 12),
                TextField(controller: fisikCtrl, keyboardType: TextInputType.number, decoration: const InputDecoration(labelText: 'Jumlah Stok Fisik Riil', border: OutlineInputBorder())),
                const SizedBox(height: 12),
                TextField(controller: alasanCtrl, decoration: const InputDecoration(labelText: 'Catatan Selisih', border: OutlineInputBorder())),
              ]),
            ),
          ),
        ),
        actions: [
          TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Batal')),
          ElevatedButton(onPressed: () async {
            final product = products.firstWhere((p) => p.id == selectedProduct);
            final ok = await gudangProv.catatOpname(StokOpnameModel(
              id: 0, unitId: unitId, namaUnit: '', productId: product.id, namaProduk: product.nama,
              stokSistem: product.stok, stokFisik: int.tryParse(fisikCtrl.text) ?? -1,
              alasan: alasanCtrl.text, tanggal: DateTime.now(),
            ));
            if (ok) {
              await produkProv.fetchProdukFromApi(unitId: unitId);
            }
            if (!ctx.mounted) return;
            Navigator.pop(ctx);
            messenger.showSnackBar(SnackBar(content: Text(ok ? 'Stok opname berhasil disimpan.' : (gudangProv.lastError ?? 'Stok opname gagal.'))));
          }, child: const Text('Simpan Opname')),
        ],
      )),
    ).whenComplete(() {
      fisikCtrl.dispose();
      alasanCtrl.dispose();
    });
  }

}
