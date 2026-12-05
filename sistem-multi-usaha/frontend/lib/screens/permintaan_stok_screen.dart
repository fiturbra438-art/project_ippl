import 'package:flutter/material.dart';
import 'package:intl/intl.dart';
import 'package:provider/provider.dart';
import '../models/permintaan_stok_model.dart';
import '../providers/permintaan_stok_provider.dart';
import '../providers/produk_provider.dart';
import '../providers/auth_provider.dart';
import '../providers/usaha_provider.dart';
import '../theme/app_theme.dart';
import '../widgets/responsive_layout.dart';
import 'dashboard_screen.dart';

class PermintaanStokScreen extends StatefulWidget {
  const PermintaanStokScreen({super.key});

  @override
  State<PermintaanStokScreen> createState() => _PermintaanStokScreenState();
}

class _PermintaanStokScreenState extends State<PermintaanStokScreen> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      context.read<PermintaanStokProvider>().fetchPermintaanFromApi();
    });
  }

  @override
  Widget build(BuildContext context) {
    final isMobile = ResponsiveLayout.isMobile(context);
    final provider = context.watch<PermintaanStokProvider>();
    final dateFormat = DateFormat('dd MMM yyyy, HH:mm');

    return Scaffold(
      appBar: AppBar(
        backgroundColor: AppTheme.surfaceWhite,
        elevation: 0,
        leading: IconButton(
          icon: const Icon(Icons.arrow_back, color: AppTheme.textPrimary),
          onPressed: () => Navigator.pushReplacement(context, MaterialPageRoute(builder: (_) => const DashboardScreen())),
        ),
        title: const Text('Permintaan Tambahan Stok (Manager)', style: TextStyle(color: AppTheme.textPrimary, fontWeight: FontWeight.bold, fontSize: 18)),
      ),
      body: ListView.separated(
        padding: EdgeInsets.symmetric(horizontal: isMobile ? 16 : 32, vertical: 20),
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
              border: Border.all(color: AppTheme.cardBorder),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    Row(
                      children: [
                        const Icon(Icons.inventory_rounded, color: AppTheme.primaryBlue, size: 20),
                        const SizedBox(width: 8),
                        Text(p.namaProduk, style: const TextStyle(fontWeight: FontWeight.bold, fontSize: 15)),
                      ],
                    ),
                    _buildStatusBadge(p.status),
                  ],
                ),
                const SizedBox(height: 6),
                Text('Pemohon: ${p.pemohon} • Unit: ${p.namaUnit}', style: const TextStyle(fontSize: 12, color: AppTheme.textSecondary)),
                const SizedBox(height: 10),
                Text('Alasan: "${p.alasan}"', style: const TextStyle(fontSize: 13, fontStyle: FontStyle.italic)),
                const Divider(height: 20),
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    Text('Permintaan: ${p.jumlahDiminta} unit • Diajukan: ${dateFormat.format(p.waktuPengajuan)}', style: const TextStyle(fontSize: 12, color: AppTheme.textMuted)),
                    if (isPending)
                      Row(
                        children: [
                          OutlinedButton(
                            onPressed: () => _updateStatus(context, p.id, approve: false),
                            style: OutlinedButton.styleFrom(foregroundColor: const Color(0xFFDC2626)),
                            child: const Text('Tolak'),
                          ),
                          const SizedBox(width: 8),
                          ElevatedButton(
                            onPressed: () => _updateStatus(context, p.id, approve: true),
                            style: ElevatedButton.styleFrom(backgroundColor: AppTheme.accentGreen),
                            child: const Text('Setujui Restok'),
                          ),
                        ],
                      ),
                  ],
                ),
              ],
            ),
          );
        },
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

    if (status == StatusPermintaanStok.disetujui) {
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

  void _showAjukanPermintaanDialog(BuildContext context) {
    final qtyCtrl = TextEditingController();
    final alasanCtrl = TextEditingController();
    final unitList = context.read<UsahaProvider>().rawDaftarUsaha;
    if (unitList.isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('Tidak ada unit yang dapat dipilih.')),
      );
      return;
    }
    final selectedUnitId = context.read<AuthProvider>().selectedUnitId;
    final unit = unitList.firstWhere(
      (item) => item.id == selectedUnitId,
      orElse: () => unitList.first,
    );
    final produkList = context.read<ProdukProvider>().daftarProduk
        .where((product) => product.unitId == unit.id)
        .toList();
    if (produkList.isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('Tidak ada produk untuk unit ini.')),
      );
      return;
    }
    int selectedProdukId = produkList.first.id;
    final messenger = ScaffoldMessenger.of(context);
    final provider = context.read<PermintaanStokProvider>();

    showDialog(
      context: context,
      builder: (ctx) => StatefulBuilder(
        builder: (dialogCtx, setDialogState) => AlertDialog(
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
          title: const Text('Form Pengajuan Tambahan Stok', style: TextStyle(fontWeight: FontWeight.bold)),
          content: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              DropdownButtonFormField<int>(
                initialValue: selectedProdukId,
                decoration: const InputDecoration(labelText: 'Pilih Produk', border: OutlineInputBorder()),
                items: produkList
                    .map((p) => DropdownMenuItem<int>(
                          value: p.id,
                          child: Text('${p.nama} (${p.sku})', overflow: TextOverflow.ellipsis),
                        ))
                    .toList(),
                onChanged: (val) {
                  if (val != null) setDialogState(() => selectedProdukId = val);
                },
              ),
              const SizedBox(height: 12),
              TextField(controller: qtyCtrl, keyboardType: TextInputType.number, decoration: const InputDecoration(labelText: 'Jumlah Tambahan yang Diminta', border: OutlineInputBorder())),
              const SizedBox(height: 12),
              TextField(controller: alasanCtrl, decoration: const InputDecoration(labelText: 'Alasan Permintaan (lonjakan pembeli, dll)', border: OutlineInputBorder())),
            ],
          ),
          actions: [
            TextButton(onPressed: () => Navigator.pop(ctx), child: const Text('Batal')),
            ElevatedButton(
              onPressed: () async {
                final chosen = produkList.firstWhere((p) => p.id == selectedProdukId);
                final success = await provider.ajukanPermintaan(
                  PermintaanStokModel(
                    id: 0,
                    unitId: unit.id,
                    namaUnit: unit.nama,
                    pemohon: '',
                    namaProduk: chosen.nama,
                    jumlahDiminta: int.tryParse(qtyCtrl.text) ?? 0,
                    alasan: alasanCtrl.text.trim(),
                    waktuPengajuan: DateTime.now(),
                  ),
                );
                if (!ctx.mounted) return;
                if (success) Navigator.pop(ctx);
                messenger.showSnackBar(
                  SnackBar(
                    content: Text(
                      success
                          ? 'Permintaan stok berhasil dikirim.'
                          : (provider.lastError ?? 'Gagal mengirim permintaan stok.'),
                    ),
                  ),
                );
              },
              child: const Text('Kirim Pengajuan'),
            ),
          ],
        ),
      ),
    ).whenComplete(() {
      qtyCtrl.dispose();
      alasanCtrl.dispose();
    });
  }

  Future<void> _updateStatus(
    BuildContext context,
    int id, {
    required bool approve,
  }) async {
    final provider = context.read<PermintaanStokProvider>();
    final success = approve
        ? await provider.setujuiPermintaan(id)
        : await provider.tolakPermintaan(id);
    if (!context.mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: Text(
          success
              ? (approve ? 'Permintaan disetujui.' : 'Permintaan ditolak.')
              : (provider.lastError ?? 'Gagal memperbarui permintaan.'),
        ),
      ),
    );
  }
}
