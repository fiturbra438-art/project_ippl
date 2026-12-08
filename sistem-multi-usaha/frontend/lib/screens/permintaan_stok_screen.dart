import 'package:flutter/material.dart';
import 'package:intl/intl.dart';
import 'package:provider/provider.dart';
import '../models/permintaan_stok_model.dart';
import '../models/user_model.dart';
import '../providers/auth_provider.dart';
import '../providers/notifikasi_provider.dart';
import '../providers/permintaan_stok_provider.dart';
import '../providers/produk_provider.dart';
import '../providers/usaha_provider.dart';
import '../theme/app_theme.dart';
import '../widgets/app_navigator.dart';
import '../widgets/responsive_layout.dart';
import 'dashboard_screen.dart';
import 'gudang_screen.dart';
import 'manager_dashboard_screen.dart';

class PermintaanStokScreen extends StatefulWidget {
  const PermintaanStokScreen({super.key});

  @override
  State<PermintaanStokScreen> createState() => _PermintaanStokScreenState();
}

class _PermintaanStokScreenState extends State<PermintaanStokScreen> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) => _refreshData());
  }

  Future<void> _refreshData() async {
    if (!mounted) return;
    final permintaanProv = context.read<PermintaanStokProvider>();
    final usahaProv = context.read<UsahaProvider>();
    final produkProv = context.read<ProdukProvider>();
    final notifProv = Provider.of<NotifikasiProvider?>(context, listen: false);

    final futures = <Future<void>>[
      permintaanProv.fetchPermintaanFromApi(),
      if (usahaProv.rawDaftarUsaha.isEmpty) usahaProv.fetchUsahaFromApi(),
      if (produkProv.daftarProduk.isEmpty) produkProv.fetchProdukFromApi(),
      if (notifProv != null) notifProv.fetchNotifikasiFromApi(),
    ];
    await Future.wait(futures);
  }

  void _navigateBack(BuildContext context, UserRole role) {
    if (role == UserRole.kepalaGudang) {
      AppNavigator.backToDashboard(context, const GudangScreen());
    } else if (role == UserRole.manager) {
      AppNavigator.backToDashboard(context, const ManagerDashboardScreen());
    } else {
      AppNavigator.backToDashboard(context, const DashboardScreen());
    }
  }

  @override
  Widget build(BuildContext context) {
    final isMobile = ResponsiveLayout.isMobile(context);
    final auth = context.watch<AuthProvider>();
    final provider = context.watch<PermintaanStokProvider>();
    final role = auth.currentUser?.role ?? UserRole.owner;
    final canApproveRestock = role == UserRole.owner || role == UserRole.kepalaGudang;
    final dateFormat = DateFormat('dd MMM yyyy, HH:mm');

    return Scaffold(
      appBar: AppBar(
        backgroundColor: AppTheme.surfaceWhite,
        elevation: 0,
        leading: IconButton(
          icon: const Icon(Icons.arrow_back, color: AppTheme.textPrimary),
          onPressed: () => _navigateBack(context, role),
        ),
        title: Row(
          children: [
            const Flexible(
              child: Text(
                'Permintaan Tambah Stok',
                overflow: TextOverflow.ellipsis,
                style: TextStyle(color: AppTheme.textPrimary, fontWeight: FontWeight.bold, fontSize: 18),
              ),
            ),
            if (provider.pendingCount > 0) ...[
              const SizedBox(width: 8),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                decoration: BoxDecoration(
                  color: const Color(0xFFD97706),
                  borderRadius: BorderRadius.circular(10),
                ),
                child: Text(
                  '${provider.pendingCount} menunggu',
                  style: const TextStyle(color: Colors.white, fontSize: 11, fontWeight: FontWeight.bold),
                ),
              ),
            ],
          ],
        ),
        actions: [
          IconButton(
            tooltip: 'Muat Ulang',
            icon: const Icon(Icons.refresh_rounded, color: AppTheme.primaryBlue),
            onPressed: _refreshData,
          ),
          const SizedBox(width: 8),
        ],
      ),
      body: SafeArea(
        top: false,
        child: Column(
        children: [
          Container(
            width: double.infinity,
            margin: EdgeInsets.fromLTRB(isMobile ? 16 : 32, 16, isMobile ? 16 : 32, 0),
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
            decoration: BoxDecoration(
              color: canApproveRestock ? AppTheme.lightBlueBg : const Color(0xFFF8FAFC),
              borderRadius: BorderRadius.circular(12),
              border: Border.all(
                color: canApproveRestock ? AppTheme.secondaryBlue.withAlpha(70) : AppTheme.cardBorder,
              ),
            ),
            child: Row(
              children: [
                Icon(
                  canApproveRestock ? Icons.verified_user_outlined : Icons.info_outline_rounded,
                  size: 18,
                  color: canApproveRestock ? AppTheme.primaryBlue : AppTheme.textSecondary,
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Text(
                    canApproveRestock
                        ? 'Otoritas ${role.label}: Saat Anda klik "Setujui Restok", stok produk di unit tujuan akan otomatis bertambah & tercatat di riwayat mutasi masuk.'
                        : 'Pengajuan Anda langsung diteruskan ke Owner & Kepala Gudang. Stok otomatis bertambah setelah permintaan disetujui.',
                    style: TextStyle(
                      fontSize: 12,
                      color: canApproveRestock ? AppTheme.primaryBlue : AppTheme.textSecondary,
                      fontWeight: FontWeight.w500,
                    ),
                  ),
                ),
              ],
            ),
          ),
          Expanded(
            child: provider.isLoading && provider.daftarPermintaan.isEmpty
                ? const Center(child: CircularProgressIndicator())
                : provider.daftarPermintaan.isEmpty
                    ? Center(
                        child: Padding(
                          padding: const EdgeInsets.all(24),
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              const Icon(Icons.inventory_2_outlined, size: 48, color: AppTheme.textMuted),
                              const SizedBox(height: 12),
                              const Text(
                                'Belum ada permintaan tambahan stok.',
                                style: TextStyle(fontWeight: FontWeight.bold, fontSize: 15, color: AppTheme.textPrimary),
                              ),
                              const SizedBox(height: 6),
                              const Text(
                                'Klik tombol "+ Ajukan Permintaan Stok" untuk meminta restok barang ke Owner / Kepala Gudang.',
                                textAlign: TextAlign.center,
                                style: TextStyle(fontSize: 12, color: AppTheme.textSecondary),
                              ),
                            ],
                          ),
                        ),
                      )
                    : ListView.separated(
                        padding: EdgeInsets.fromLTRB(isMobile ? 16 : 32, 16, isMobile ? 16 : 32, 88),
                        itemCount: provider.daftarPermintaan.length,
                        separatorBuilder: (_, __) => const SizedBox(height: 12),
                        itemBuilder: (context, index) {
                          final p = provider.daftarPermintaan[index];
                          final isPending = p.status == StatusPermintaanStok.pending;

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
                                          const Icon(Icons.inventory_rounded, color: AppTheme.primaryBlue, size: 20),
                                          const SizedBox(width: 8),
                                          Expanded(
                                            child: Text(
                                              p.namaProduk,
                                              overflow: TextOverflow.ellipsis,
                                              style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 15),
                                            ),
                                          ),
                                        ],
                                      ),
                                    ),
                                    const SizedBox(width: 8),
                                    _buildStatusBadge(p.status),
                                  ],
                                ),
                                const SizedBox(height: 6),
                                Text(
                                  'Pemohon: ${p.pemohon} • Unit: ${p.namaUnit}',
                                  style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary),
                                ),
                                if (p.alasan.isNotEmpty) ...[
                                  const SizedBox(height: 8),
                                  Text('Alasan: "${p.alasan}"', style: const TextStyle(fontSize: 13, fontStyle: FontStyle.italic)),
                                ],
                                if (p.diprosesOleh != null && p.diprosesOleh!.isNotEmpty) ...[
                                  const SizedBox(height: 6),
                                  Text(
                                    'Diproses oleh: ${p.diprosesOleh}${p.waktuDiproses != null ? ' • ${dateFormat.format(p.waktuDiproses!)}' : ''}',
                                    style: const TextStyle(fontSize: 11, color: AppTheme.textSecondary, fontWeight: FontWeight.w600),
                                  ),
                                ],
                                const Divider(height: 20),
                                Wrap(
                                  alignment: WrapAlignment.spaceBetween,
                                  crossAxisAlignment: WrapCrossAlignment.center,
                                  spacing: 12,
                                  runSpacing: 8,
                                  children: [
                                    Text(
                                      'Permintaan: +${p.jumlahDiminta} unit • Diajukan: ${dateFormat.format(p.waktuPengajuan)}',
                                      style: const TextStyle(fontSize: 12, color: AppTheme.textMuted),
                                    ),
                                    if (isPending && canApproveRestock)
                                      Wrap(
                                        spacing: 8,
                                        runSpacing: 8,
                                        children: [
                                          OutlinedButton(
                                            onPressed: () => _updateStatus(context, p, approve: false),
                                            style: OutlinedButton.styleFrom(foregroundColor: const Color(0xFFDC2626)),
                                            child: const Text('Tolak'),
                                          ),
                                          ElevatedButton.icon(
                                            onPressed: () => _updateStatus(context, p, approve: true),
                                            style: ElevatedButton.styleFrom(
                                              backgroundColor: AppTheme.accentGreen,
                                              foregroundColor: Colors.white,
                                            ),
                                            icon: const Icon(Icons.check_circle_outline_rounded, size: 16),
                                            label: const Text('Setujui & Tambah Stok'),
                                          ),
                                        ],
                                      )
                                    else if (isPending)
                                      Container(
                                        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
                                        decoration: BoxDecoration(
                                          color: const Color(0xFFFEF3C7),
                                          borderRadius: BorderRadius.circular(8),
                                        ),
                                        child: const Text(
                                          'Menunggu persetujuan Owner / Kepala Gudang',
                                          style: TextStyle(fontSize: 11, fontWeight: FontWeight.w600, color: Color(0xFF92400E)),
                                        ),
                                      ),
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
      ),
      floatingActionButton: FloatingActionButton.extended(
        backgroundColor: AppTheme.primaryBlue,
        foregroundColor: Colors.white,
        onPressed: () => _showAjukanPermintaanDialog(context),
        icon: const Icon(Icons.add),
        label: const Text('Ajukan Permintaan Stok'),
      ),
    );
  }

  Widget _buildStatusBadge(StatusPermintaanStok status) {
    Color bg = const Color(0xFFFEF3C7);
    Color text = const Color(0xFFD97706);

    if (status == StatusPermintaanStok.disetujui || status == StatusPermintaanStok.selesai) {
      bg = AppTheme.lightGreenBg;
      text = AppTheme.accentGreen;
    } else if (status == StatusPermintaanStok.ditolak) {
      bg = const Color(0xFFFEF2F2);
      text = const Color(0xFFDC2626);
    }

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
      decoration: BoxDecoration(color: bg, borderRadius: BorderRadius.circular(8)),
      child: Text(
        status.name.toUpperCase(),
        style: TextStyle(fontWeight: FontWeight.bold, fontSize: 11, color: text),
      ),
    );
  }

  Future<void> _showAjukanPermintaanDialog(BuildContext context) async {
    final auth = context.read<AuthProvider>();
    final usahaProv = context.read<UsahaProvider>();
    final produkProv = context.read<ProdukProvider>();
    final messenger = ScaffoldMessenger.of(context);

    if (usahaProv.rawDaftarUsaha.isEmpty) {
      await usahaProv.fetchUsahaFromApi();
    }
    if (!context.mounted) return;

    final unitList = usahaProv.getDaftarUsahaForUser(
      auth.currentUser?.unitAksesIds ?? const [],
      auth.isOwner,
    );
    if (unitList.isEmpty) {
      messenger.showSnackBar(
        const SnackBar(content: Text('Tidak ada unit usaha yang dapat dipilih.')),
      );
      return;
    }

    int selectedUnitId = unitList.any((u) => u.id == auth.selectedUnitId)
        ? auth.selectedUnitId!
        : unitList.first.id;

    if (produkProv.daftarProduk.where((p) => p.unitId == selectedUnitId && !p.isJasa).isEmpty) {
      await produkProv.fetchProdukFromApi(unitId: selectedUnitId);
    }
    if (!context.mounted) return;

    final qtyCtrl = TextEditingController();
    final alasanCtrl = TextEditingController();
    final provider = context.read<PermintaanStokProvider>();
    final notifProv = Provider.of<NotifikasiProvider?>(context, listen: false);

    List<dynamic> produkForUnit(int uid) =>
        produkProv.daftarProduk.where((p) => p.unitId == uid && !p.isJasa).toList();

    var currentProdukList = produkProv.daftarProduk
        .where((p) => p.unitId == selectedUnitId && !p.isJasa)
        .toList();
    int? selectedProdukId = currentProdukList.isNotEmpty ? currentProdukList.first.id : null;
    bool isSubmitting = false;

    showDialog<void>(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (dialogCtx, setDialogState) {
          currentProdukList = produkProv.daftarProduk
              .where((p) => p.unitId == selectedUnitId && !p.isJasa)
              .toList();
          if (currentProdukList.isEmpty) {
            selectedProdukId = null;
          } else if (selectedProdukId == null ||
              !currentProdukList.any((p) => p.id == selectedProdukId)) {
            selectedProdukId = currentProdukList.first.id;
          }

          final chosenUnit = unitList.firstWhere(
            (u) => u.id == selectedUnitId,
            orElse: () => unitList.first,
          );

          return AlertDialog(
            insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
            title: const Text('Form Pengajuan Tambahan Stok', style: TextStyle(fontWeight: FontWeight.bold)),
            content: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 440),
              child: SizedBox(
                width: double.maxFinite,
                child: SingleChildScrollView(
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (unitList.length > 1) ...[
                        DropdownButtonFormField<int>(
                          key: ValueKey('unit_req_$selectedUnitId'),
                          isExpanded: true,
                          initialValue: selectedUnitId,
                          decoration: const InputDecoration(
                            labelText: 'Unit Usaha',
                            border: OutlineInputBorder(),
                          ),
                          items: unitList
                              .map(
                                (u) => DropdownMenuItem<int>(
                                  value: u.id,
                                  child: Text(u.nama, overflow: TextOverflow.ellipsis),
                                ),
                              )
                              .toList(),
                          onChanged: isSubmitting
                              ? null
                              : (val) async {
                                  if (val == null || val == selectedUnitId) return;
                                  setDialogState(() {
                                    selectedUnitId = val;
                                    selectedProdukId = null;
                                  });
                                  if (produkForUnit(val).isEmpty) {
                                    await produkProv.fetchProdukFromApi(unitId: val);
                                    if (dialogCtx.mounted) setDialogState(() {});
                                  }
                                },
                        ),
                        const SizedBox(height: 12),
                      ],
                      if (currentProdukList.isEmpty)
                        Container(
                          padding: const EdgeInsets.all(12),
                          decoration: BoxDecoration(
                            color: const Color(0xFFFEF3C7),
                            borderRadius: BorderRadius.circular(8),
                          ),
                          child: const Text(
                            'Belum ada produk fisik/rental di unit ini (item bertipe Jasa tidak memerlukan stok).',
                            style: TextStyle(fontSize: 12, color: Color(0xFF92400E)),
                          ),
                        )
                      else
                        DropdownButtonFormField<int>(
                          key: ValueKey('prod_req_${selectedUnitId}_$selectedProdukId'),
                          isExpanded: true,
                          initialValue: selectedProdukId,
                          decoration: const InputDecoration(
                            labelText: 'Pilih Produk (Barang / Rental)',
                            border: OutlineInputBorder(),
                          ),
                          items: currentProdukList
                              .map(
                                (p) => DropdownMenuItem<int>(
                                  value: p.id,
                                  child: Text(
                                    '${p.nama} (${p.sku}) • Stok: ${p.stok}',
                                    overflow: TextOverflow.ellipsis,
                                  ),
                                ),
                              )
                              .toList(),
                          onChanged: isSubmitting
                              ? null
                              : (val) {
                                  if (val != null) setDialogState(() => selectedProdukId = val);
                                },
                        ),
                      const SizedBox(height: 12),
                      TextField(
                        controller: qtyCtrl,
                        keyboardType: TextInputType.number,
                        decoration: const InputDecoration(
                          labelText: 'Jumlah Tambahan yang Diminta *',
                          hintText: 'Contoh: 20',
                          border: OutlineInputBorder(),
                        ),
                      ),
                      const SizedBox(height: 12),
                      TextField(
                        controller: alasanCtrl,
                        decoration: const InputDecoration(
                          labelText: 'Alasan Permintaan (lonjakan pembeli, dll)',
                          border: OutlineInputBorder(),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
            actions: [
              TextButton(
                onPressed: isSubmitting ? null : () => Navigator.pop(ctx),
                child: const Text('Batal'),
              ),
              ElevatedButton(
                onPressed: isSubmitting || selectedProdukId == null
                    ? null
                    : () async {
                        final qty = int.tryParse(qtyCtrl.text.trim()) ?? 0;
                        if (qty <= 0) {
                          messenger.showSnackBar(
                            const SnackBar(content: Text('Jumlah stok yang diminta harus lebih dari 0.')),
                          );
                          return;
                        }
                        final chosen = currentProdukList.firstWhere((p) => p.id == selectedProdukId);
                        setDialogState(() => isSubmitting = true);
                        final success = await provider.ajukanPermintaan(
                          PermintaanStokModel(
                            id: 0,
                            unitId: chosenUnit.id,
                            productId: chosen.id,
                            namaUnit: chosenUnit.nama,
                            pemohon: '',
                            namaProduk: chosen.nama,
                            jumlahDiminta: qty,
                            alasan: alasanCtrl.text.trim(),
                            waktuPengajuan: DateTime.now(),
                          ),
                        );
                        if (!dialogCtx.mounted) return;
                        setDialogState(() => isSubmitting = false);
                        if (success) {
                          notifProv?.fetchNotifikasiFromApi();
                          Navigator.pop(ctx);
                        }
                        messenger.showSnackBar(
                          SnackBar(
                            backgroundColor: success ? AppTheme.accentGreen : const Color(0xFFDC2626),
                            content: Text(
                              success
                                  ? (provider.lastMessage ?? 'Permintaan stok berhasil dikirim ke Owner & Kepala Gudang.')
                                  : (provider.lastError ?? 'Gagal mengirim permintaan stok.'),
                            ),
                          ),
                        );
                      },
                child: isSubmitting
                    ? const SizedBox(
                        width: 16,
                        height: 16,
                        child: CircularProgressIndicator(strokeWidth: 2, color: Colors.white),
                      )
                    : const Text('Kirim Pengajuan'),
              ),
            ],
          );
        },
      ),
    ).whenComplete(() {
      qtyCtrl.dispose();
      alasanCtrl.dispose();
    });
  }

  Future<void> _updateStatus(
    BuildContext context,
    PermintaanStokModel req, {
    required bool approve,
  }) async {
    final provider = context.read<PermintaanStokProvider>();
    final produkProv = context.read<ProdukProvider>();
    final notifProv = Provider.of<NotifikasiProvider?>(context, listen: false);
    final success = approve
        ? await provider.setujuiPermintaan(req.id)
        : await provider.tolakPermintaan(req.id);
    if (!context.mounted) return;
    if (success) {
      if (approve) {
        // Segarkan stok produk agar POS & Katalog langsung menampilkan stok terbaru
        await produkProv.fetchProdukFromApi(unitId: req.unitId);
      }
      notifProv?.fetchNotifikasiFromApi();
    }
    if (!context.mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        backgroundColor: success
            ? (approve ? AppTheme.accentGreen : const Color(0xFF475569))
            : const Color(0xFFDC2626),
        content: Text(
          success
              ? (provider.lastMessage ??
                  (approve
                      ? 'Permintaan disetujui & stok otomatis ditambahkan.'
                      : 'Permintaan ditolak.'))
              : (provider.lastError ?? 'Gagal memperbarui permintaan.'),
        ),
      ),
    );
  }
}
