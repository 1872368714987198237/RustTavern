package tt.client.data

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Handler
import android.os.Looper
import okhttp3.Call
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import java.io.IOException
import java.net.Inet4Address
import java.net.NetworkInterface
import java.util.Collections
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

/** A `rusttavern` server found on the local network. */
data class DiscoveredServer(val name: String, val host: String, val port: Int) {
    val baseUrl: String get() = "http://$host:$port"
}

/**
 * LAN discovery for HarmonyOS 4.2 / Android phones:
 * 1. `NsdManager` browses `_http._tcp.` services (and verifies `/api/v1/health`);
 * 2. A plain /24 subnet probe finds servers that do not advertise mDNS.
 * All callbacks are delivered on the main thread.
 */
object LanDiscovery {
    const val SERVICE_TYPE = "_http._tcp."
    const val DEFAULT_PORT = 8000

    /** A cancellable discovery run. */
    class Session internal constructor(private val cancelAction: () -> Unit) {
        private val cancelled = AtomicBoolean(false)

        fun cancel() {
            if (cancelled.compareAndSet(false, true)) cancelAction()
        }
    }

    /** Runs NSD discovery and subnet probing together, deduplicating by base URL. */
    fun scan(
        context: Context,
        port: Int = DEFAULT_PORT,
        onFound: (DiscoveredServer) -> Unit,
        onFinished: () -> Unit,
    ): Session {
        val handler = Handler(Looper.getMainLooper())
        val seen: MutableSet<String> = ConcurrentHashMap.newKeySet()
        val pending = AtomicInteger(2)
        val finished = AtomicBoolean(false)

        fun completeOne() {
            if (pending.decrementAndGet() == 0 && finished.compareAndSet(false, true)) {
                handler.post { onFinished() }
            }
        }

        fun emit(server: DiscoveredServer) {
            if (seen.add(server.baseUrl)) {
                handler.post { onFound(server) }
            }
        }

        val nsd = discover(context, onFound = { emit(it) }, onFinished = { completeOne() })
        val subnet = probeSubnet(port = port, onFound = { emit(it) }, onFinished = { completeOne() })
        return Session {
            nsd.cancel()
            subnet.cancel()
        }
    }

    /** Browses `_http._tcp.` via `NsdManager`; only healthy RustTavern servers are emitted. */
    fun discover(
        context: Context,
        timeoutMs: Long = 5000L,
        onFound: (DiscoveredServer) -> Unit,
        onFinished: () -> Unit,
    ): Session {
        val handler = Handler(Looper.getMainLooper())
        val finished = AtomicBoolean(false)
        val stopped = AtomicBoolean(false)
        val nsd = context.applicationContext.getSystemService(Context.NSD_SERVICE) as? NsdManager
        if (nsd == null) {
            handler.post { onFinished() }
            return Session {}
        }

        var discoveryListener: NsdManager.DiscoveryListener? = null
        val finish = Runnable {
            if (finished.compareAndSet(false, true)) {
                stopped.set(true)
                discoveryListener?.let { listener ->
                    runCatching { nsd.stopServiceDiscovery(listener) }
                }
                handler.post { onFinished() }
            }
        }

        val discovery = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(regType: String) = Unit
            override fun onServiceLost(service: NsdServiceInfo) = Unit
            override fun onDiscoveryStopped(serviceType: String) = Unit

            override fun onServiceFound(service: NsdServiceInfo) {
                if (stopped.get()) return
                if (!service.serviceType.orEmpty().startsWith(SERVICE_TYPE)) return
                val resolveListener = object : NsdManager.ResolveListener {
                    override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) = Unit

                    @Suppress("DEPRECATION")
                    override fun onServiceResolved(serviceInfo: NsdServiceInfo) {
                        if (stopped.get()) return
                        val host = serviceInfo.host?.hostAddress ?: return
                        val port = serviceInfo.port
                        val name = serviceInfo.serviceName?.takeIf { it.isNotBlank() } ?: "RustTavern"
                        probeHost(host, port, timeoutMs = 1200L) { ok ->
                            if (ok && !stopped.get()) {
                                handler.post {
                                    if (!stopped.get()) onFound(DiscoveredServer(name, host, port))
                                }
                            }
                        }
                    }
                }
                runCatching { nsd.resolveService(service, resolveListener) }
            }

            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                runCatching { nsd.stopServiceDiscovery(this) }
                finish.run()
            }

            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {
                finish.run()
            }
        }
        discoveryListener = discovery

        val started = runCatching {
            nsd.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, discovery)
        }.isSuccess
        if (!started) {
            finish.run()
        } else {
            handler.postDelayed(finish, timeoutMs)
        }
        return Session { handler.post { finish.run() } }
    }

    /**
     * Probes every host in the local /24 subnets (plus loopback) for
     * `GET /api/v1/health == "ok"`.
     */
    fun probeSubnet(
        port: Int = DEFAULT_PORT,
        timeoutMs: Long = 400L,
        onFound: (DiscoveredServer) -> Unit,
        onFinished: () -> Unit,
    ): Session {
        val handler = Handler(Looper.getMainLooper())
        val cancelled = AtomicBoolean(false)
        val finished = AtomicBoolean(false)
        val hosts = LinkedHashSet<String>()
        localIPv4Addresses().forEach { address -> hosts += subnetHosts(address) }
        hosts += "127.0.0.1"

        val executor = Executors.newFixedThreadPool(24)
        val client = OkHttpClient.Builder()
            .connectTimeout(timeoutMs, TimeUnit.MILLISECONDS)
            .readTimeout(timeoutMs, TimeUnit.MILLISECONDS)
            .retryOnConnectionFailure(false)
            .build()
        val calls: MutableSet<Call> = ConcurrentHashMap.newKeySet()
        val seen: MutableSet<String> = ConcurrentHashMap.newKeySet()
        val remaining = AtomicInteger(hosts.size)

        fun finish() {
            if (!finished.compareAndSet(false, true)) return
            runCatching { executor.shutdownNow() }
            handler.post { onFinished() }
        }

        if (hosts.isEmpty()) {
            finish()
            return Session {}
        }

        hosts.forEach { host ->
            if (cancelled.get()) return@forEach
            val task = Runnable {
                if (cancelled.get()) {
                    if (remaining.decrementAndGet() == 0) finish()
                } else {
                    val request = Request.Builder().url("http://$host:$port/api/v1/health").get().build()
                    val call = client.newCall(request)
                    calls += call
                    var healthy = false
                    try {
                        call.execute().use { response ->
                            healthy = response.isSuccessful && response.body?.string()?.trim() == "ok"
                        }
                    } catch (_: Exception) {
                        healthy = false
                    } finally {
                        calls -= call
                    }
                    if (healthy && !cancelled.get() && seen.add(host)) {
                        handler.post {
                            if (!cancelled.get()) {
                                onFound(DiscoveredServer("RustTavern ($host)", host, port))
                            }
                        }
                    }
                    if (remaining.decrementAndGet() == 0) finish()
                }
            }
            try {
                executor.execute(task)
            } catch (_: RejectedExecutionException) {
                if (remaining.decrementAndGet() == 0) finish()
            }
        }

        return Session {
            if (cancelled.compareAndSet(false, true)) {
                calls.forEach { call -> runCatching { call.cancel() } }
                runCatching { executor.shutdownNow() }
                handler.post {
                    if (finished.compareAndSet(false, true)) onFinished()
                }
            }
        }
    }

    /** Verifies that `host:port` answers `/api/v1/health` with `ok`. */
    fun probeHost(
        host: String,
        port: Int,
        timeoutMs: Long = 600L,
        onResult: (Boolean) -> Unit,
    ) {
        val client = OkHttpClient.Builder()
            .connectTimeout(timeoutMs, TimeUnit.MILLISECONDS)
            .readTimeout(timeoutMs, TimeUnit.MILLISECONDS)
            .retryOnConnectionFailure(false)
            .build()
        val request = Request.Builder().url("http://$host:$port/api/v1/health").get().build()
        client.newCall(request).enqueue(object : okhttp3.Callback {
            override fun onFailure(call: Call, e: IOException) = onResult(false)

            override fun onResponse(call: Call, response: Response) {
                response.use { res ->
                    onResult(res.isSuccessful && res.body?.string()?.trim() == "ok")
                }
            }
        })
    }

    private fun localIPv4Addresses(): List<Inet4Address> {
        val result = mutableListOf<Inet4Address>()
        val interfaces = runCatching { NetworkInterface.getNetworkInterfaces() }.getOrNull()
            ?: return result
        for (iface in Collections.list(interfaces)) {
            val up = runCatching { iface.isUp }.getOrDefault(false)
            val loopback = runCatching { iface.isLoopback }.getOrDefault(false)
            if (!up || loopback) continue
            for (address in Collections.list(iface.inetAddresses)) {
                val v4 = address as? Inet4Address ?: continue
                if (v4.isLoopbackAddress || v4.isLinkLocalAddress) continue
                result += v4
            }
        }
        return result
    }

    private fun subnetHosts(local: Inet4Address): List<String> {
        val octets = local.address
        val prefix = "${octets[0].toInt() and 0xFF}.${octets[1].toInt() and 0xFF}.${octets[2].toInt() and 0xFF}"
        return (1..254).map { "$prefix.$it" }
    }
}
